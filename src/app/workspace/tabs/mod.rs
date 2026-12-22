//! The window's tabs: one tab and its split tree (`tab`), the strip of them and which one is
//! shown (`tab_set`), and going back to the tab shown before (`history`). Start with `tab`.

pub(in crate::app) mod history;
pub(in crate::app) mod tab;
pub(in crate::app) mod tab_set;
