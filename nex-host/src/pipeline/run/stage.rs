//! Giving a stage's agent its task: a fresh agent in its folder or worktree, or a new task
//! for the one it already has.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

use nex_host::proto::{MessageKind, Payload, Request};

use crate::client;
use crate::pipeline::spec::{Pipeline, Stage};

use super::alive;
use super::title::Title;

/// What a run keeps across its stages.
pub(super) struct Ctx<'a> {
    pub(super) p: &'a Pipeline,
    pub(super) me: Option<String>,
    pub(super) cwd: PathBuf,
    pub(super) stem: String,
    pub(super) env: Vec<(String, String)>,
    /// Stage name → the worktree it was given (kept across retries).
    pub(super) trees: HashMap<String, PathBuf>,
    /// Stage name → the agent it was last given to.
    pub(super) agents: HashMap<String, String>,
    pub(super) title: Title,
}

impl Ctx<'_> {
    /// Start stage `s` on `body` in a fresh agent: in its worktree (a new one when `fresh`,
    /// else the one it had) or the run's folder, as one of the run's children.
    pub(super) fn spawn(&mut self, s: &Stage, body: String, fresh: bool) -> io::Result<String> {
        let dir = if !s.worktree {
            self.cwd.clone()
        } else if let Some(t) = self.trees.get(&s.name).filter(|_| !fresh) {
            t.clone()
        } else {
            let t = crate::commands::worktree(&self.cwd, &format!("{}-{}", self.stem, s.name))?;
            println!("worktree ({}): {}", s.name, nex_host::paths::tilde(&t));
            self.trees.entry(s.name.clone()).or_insert_with(|| t.clone());
            t
        };
        let r = client::request(
            &Request::Spawn {
                name: s.name.clone(),
                kind: self.kind(s),
                argv: s.command.clone().unwrap_or_default(),
                cwd: Some(dir.to_string_lossy().into_owned()),
                env: Some(stage_env(&self.env, s)),
                parent: self.me.clone(),
                role: Some(s.role.clone().unwrap_or_else(|| s.name.clone())),
                task: body,
            },
            true,
        )?;
        Ok(r.id.unwrap_or_default())
    }

    /// Give agent `id` a new task.
    pub(super) fn task(&self, id: &str, body: String) -> io::Result<()> {
        client::send(self.me.clone(), id, MessageKind::Task, Payload::text(body))?;
        Ok(())
    }

    /// Give stage `s`'s agent `body`: `id` gets it as a new task if it's still alive, else a
    /// fresh agent is started on it. Returns the id of the one that has it.
    pub(super) fn assign(&mut self, s: &Stage, id: Option<&str>, body: String) -> io::Result<String> {
        match id {
            Some(id) if alive(id) => {
                self.task(id, body)?;
                Ok(id.into())
            }
            _ => self.spawn(s, body, false),
        }
    }

    pub(super) fn kind(&self, s: &Stage) -> Option<String> {
        kind_of(self.p, s)
    }
}

/// What `s` runs: its own `kind`, else the CLI its `command` is, else the pipeline's `kind`.
pub(in crate::pipeline) fn kind_of(p: &Pipeline, s: &Stage) -> Option<String> {
    let by_command = || nex_host::clis::detect(s.command.as_deref()?).map(|c| c.kind().to_string());
    s.kind.clone().or_else(by_command).or_else(|| p.kind.clone())
}

/// The runner's environment with stage `s`'s `env` on top.
pub(in crate::pipeline) fn stage_env(base: &[(String, String)], s: &Stage) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = base.iter().filter(|(k, _)| !s.env.contains_key(k)).cloned().collect();
    env.extend(s.env.iter().map(|(k, v)| (k.clone(), v.clone())));
    env
}
