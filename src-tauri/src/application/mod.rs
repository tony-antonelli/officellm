pub mod account;
pub mod agents;
pub mod builds;
pub mod chat;
pub mod guide;
pub mod history;
pub mod learn;
pub mod plugins;
pub mod projects;
pub mod registry;
pub mod remote_control;
pub mod scope;
pub mod setup;
pub mod skills;
pub mod study;
pub mod suggest;
pub mod sync;
pub mod tools;

#[cfg(test)]
mod flow_tests;
#[cfg(test)]
mod remote_tests;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tools_tests;
