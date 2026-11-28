#![forbid(unsafe_code)]

use std::time::SystemTime;

use netscope_domain::{NetworkScope, Observation};

pub trait Clock {
    fn now(&self) -> SystemTime;
}

pub trait NetworkAdapter {
    fn observations(&self, scope: &NetworkScope) -> Vec<Observation>;
}

pub mod discovery;
pub mod monitoring;

pub mod service;

pub mod executor;

pub mod pacing;

pub mod alerts;
