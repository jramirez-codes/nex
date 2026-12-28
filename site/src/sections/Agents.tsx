import Chapter from '../components/Chapter'
import { desktopOf, usePlatform } from '../platform'

/** Copy follows the README's "Agents" section and nex-host/README.md's "Pipelines". */
const POINTS = [
  {
    title: 'Cards in sections',
    body: 'Pipelines first, then agents that need you, are working, done or idle. A card shows the agent, its task, folder and tab, with its status as a badge. A piece of Liquid Glass glides from card to card.',
  },
  {
    title: 'Pipelines at a glance',
    body: 'A pipeline in .nex/pipelines/ runs stages of agents in worktrees of their own. Its card shows the run as one progress bar, a segment per stage.',
  },
  {
    title: 'Agents outlive the pane',
    body: 'On an ssh host, agents keep running when you close the pane, drop the connection or quit nex. Idle Claude Code ones sleep to save memory. Pin the pane with Ctrl+Shift+P and it follows you from tab to tab.',
  },
]

export default function Agents() {
  const mod = desktopOf(usePlatform()) === 'mac' ? 'Cmd' : 'Ctrl'
  return (
    <Chapter
      id="agents"
      eyebrow="Agents"
      accent="violet"
      title={['Your agents.', 'All in view.']}
      lede={<>Claude Code, Codex, Pi and OpenCode, in any tab or on any server. Press <kbd>{mod}+Shift+A</kbd> to see which one needs you, and jump straight to it.</>}
      clip={{
        name: 'agents',
        label: 'A pipeline of agents starts over ssh; Ctrl+Shift+A opens the Agents pane with the run’s card and its segmented progress bar, the team opens, a piece of glass glides from card to card, and Enter jumps into a helper in a tab of its own, then back to the first tab',
      }}
      fallback={{
        name: 'promo',
        label: 'The nex trailer: splits, scrollback search, files, a git diff and ssh, then a pipeline of agents in the Agents pane with one of its agents jumped into, and a project note',
        size: [1920, 1080],
      }}
      points={POINTS}
    />
  )
}
