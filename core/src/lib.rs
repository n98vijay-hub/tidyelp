//! Tidyelp's engine. Kept free of UI code so it can be tested on any machine
//! and reused by the desktop app, a background service, or a CLI.

pub mod organizer;
pub mod sensitive;
pub mod system;
pub mod antivirus;
pub mod problems;
pub mod storage;
pub mod digest;
pub mod brain;
pub mod safefs;
pub mod cloud;
pub mod db;
pub mod actions;
pub mod extract;
pub mod guardian;
pub mod rules;
pub mod watch;
pub mod planner;
pub mod context;
pub mod tasks;
pub mod care;
pub mod autopilot;
pub mod activity;
pub mod jobs;
pub mod policy;
pub mod trust;
pub mod tidy;
