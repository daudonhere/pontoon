//! Build the live runtime: config, catalog, detection, drivers, registry.

use std::collections::HashMap;
use std::sync::Arc;

use crate::catalog::{Catalog, DriverKind};
use crate::config::Config;
use crate::detect::{self, ToolRuntime};
use crate::driver::{CommandDriver, Driver, OpencodeDriver};
use crate::error::BridgeResult;
use crate::key;
use crate::model::ModelStatus;
use crate::registry::Registry;

pub struct Core {
    pub config: Config,
    pub catalog: Catalog,
    pub runtimes: Vec<ToolRuntime>,
    pub drivers: HashMap<String, Arc<dyn Driver>>,
    pub registry: Registry,
    pub key: String,
}

impl Core {
    pub fn load() -> BridgeResult<Self> {
        let config = Config::load()?;
        let catalog = Catalog::load()?;
        let runtimes = detect::resolve(&catalog, &config);

        let mut drivers: HashMap<String, Arc<dyn Driver>> = HashMap::new();
        let mut base_status = HashMap::new();
        for runtime in &runtimes {
            base_status.insert(runtime.def.id.clone(), runtime.model_status());
            let driver: Option<Arc<dyn Driver>> = match runtime.def.driver {
                DriverKind::Opencode => OpencodeDriver::new(runtime, &config)
                    .map(|driver| Arc::new(driver) as Arc<dyn Driver>),
                DriverKind::Command => CommandDriver::new(runtime, &config)
                    .map(|driver| Arc::new(driver) as Arc<dyn Driver>),
            };
            if let Some(driver) = driver {
                drivers.insert(driver.id().to_string(), driver);
            }
        }

        let registry = Registry::new(drivers.clone(), base_status, config.models_ttl);
        let key = key::load_or_create()?;
        Ok(Self {
            config,
            catalog,
            runtimes,
            drivers,
            registry,
            key,
        })
    }

    pub fn runtime(&self, id: &str) -> Option<&ToolRuntime> {
        self.runtimes.iter().find(|runtime| runtime.def.id == id)
    }

    pub fn enabled_models(&self) -> usize {
        self.drivers.len()
    }

    pub fn driver_statuses(&self) -> HashMap<String, ModelStatus> {
        self.runtimes
            .iter()
            .map(|runtime| (runtime.def.id.clone(), runtime.model_status()))
            .collect()
    }
}
