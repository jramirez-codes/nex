//! An agent's session as `list` and `watch` report it: looked up from its CLI's files, its
//! foreground job and its screen, which is slow, so each agent keeps the last one for a short
//! while and every caller (`watch`, message delivery, the sleep tick) shares it.
