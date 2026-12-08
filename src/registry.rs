//! Merge models from every driver, namespace their ids, resolve requests.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use futures_util::future::join_all;
use tokio::sync::RwLock;

use crate::driver::Driver;
use crate::model::{ModelStatus, PublicModel, ResolvedModel};

struct Cache {
    at: Instant,
    models: Vec<PublicModel>,
    by_alias: HashMap<String, usize>,
}

pub struct Registry {
    drivers: HashMap<String, Arc<dyn Driver>>,
    base_status: HashMap<String, ModelStatus>,
    ttl: Duration,
    cache: RwLock<Option<Cache>>,
    ready: RwLock<HashSet<String>>,
    failed: RwLock<HashSet<String>>,
    last_forced: Mutex<Instant>,
}

impl Registry {
    pub fn new(
        drivers: HashMap<String, Arc<dyn Driver>>,
        base_status: HashMap<String, ModelStatus>,
        ttl: Duration,
    ) -> Self {
        Self {
            drivers,
            base_status,
            ttl,
            cache: RwLock::new(None),
            ready: RwLock::new(HashSet::new()),
            failed: RwLock::new(HashSet::new()),
            last_forced: Mutex::new(Instant::now() - Duration::from_secs(60)),
        }
    }

    pub fn driver(&self, id: &str) -> Option<Arc<dyn Driver>> {
        self.drivers.get(id).cloned()
    }

    pub async fn list(&self) -> Vec<PublicModel> {
        let mut guard = self.cache.write().await;
        if let Some(cache) = guard.as_ref()
            && cache.at.elapsed() < self.ttl
        {
            let models = cache.models.clone();
            drop(guard);
            return self.with_ready(models).await;
        }
        let cache = self.load().await;
        let models = cache.models.clone();
        *guard = Some(cache);
        drop(guard);
        self.with_ready(models).await
    }

    pub async fn resolve(&self, input: &str) -> Option<ResolvedModel> {
        let key = normalize(input);
        if let Some(model) = self.lookup(&key).await {
            return Some(model);
        }
        let should_refresh = self
            .last_forced
            .lock()
            .map(|last| last.elapsed() > Duration::from_secs(5))
            .unwrap_or(false);
        if should_refresh {
            if let Ok(mut last) = self.last_forced.lock() {
                *last = Instant::now();
            }
            *self.cache.write().await = None;
            self.list().await;
            return self.lookup(&key).await;
        }
        None
    }

    pub async fn mark_ready(&self, public_id: &str) {
        self.ready.write().await.insert(public_id.to_string());
        self.failed.write().await.remove(public_id);
    }

    pub async fn mark_failed(&self, public_id: &str) {
        self.failed.write().await.insert(public_id.to_string());
        self.ready.write().await.remove(public_id);
    }

    pub async fn invalidate(&self) {
        *self.cache.write().await = None;
    }

    async fn lookup(&self, key: &str) -> Option<ResolvedModel> {
        let guard = self.cache.read().await;
        let cache = guard.as_ref()?;
        let index = *cache.by_alias.get(key)?;
        let model = cache.models.get(index)?.clone();
        drop(guard);
        let status = self.status_of(&model).await;
        Some(ResolvedModel {
            public_id: model.id,
            driver: model.driver,
            target: model.target,
            display: model.display,
            provider: model.provider,
            status,
        })
    }

    async fn with_ready(&self, mut models: Vec<PublicModel>) -> Vec<PublicModel> {
        let ready = self.ready.read().await;
        let failed = self.failed.read().await;
        for model in &mut models {
            if ready.contains(&model.id) {
                model.status = ModelStatus::Ready;
            } else if failed.contains(&model.id) {
                model.status = ModelStatus::Error;
            }
        }
        models
    }

    async fn status_of(&self, model: &PublicModel) -> ModelStatus {
        if self.ready.read().await.contains(&model.id) {
            return ModelStatus::Ready;
        }
        if self.failed.read().await.contains(&model.id) {
            return ModelStatus::Error;
        }
        model.status
    }

    async fn load(&self) -> Cache {
        let mut ids: Vec<&String> = self.drivers.keys().collect();
        ids.sort();
        let futures = ids.iter().map(|id| {
            let driver = self
                .drivers
                .get(*id)
                .expect("driver id came from the map")
                .clone();
            async move { ((*id).clone(), driver.list_models().await) }
        });
        let results = join_all(futures).await;

        let mut models: Vec<PublicModel> = Vec::new();
        let mut by_alias: HashMap<String, usize> = HashMap::new();
        let mut seen: HashSet<String> = HashSet::new();

        for (driver_id, result) in results {
            let found = match result {
                Ok(found) => found,
                Err(error) => {
                    tracing::warn!(driver = %driver_id, "model discovery failed: {error}");
                    continue;
                }
            };
            let Some(driver) = self.drivers.get(&driver_id) else {
                continue;
            };
            let mut leaf_counts: HashMap<String, usize> = HashMap::new();
            for model in &found {
                *leaf_counts.entry(model.leaf()).or_default() += 1;
            }
            let base_status = self
                .base_status
                .get(&driver_id)
                .copied()
                .unwrap_or(ModelStatus::Listed);

            for upstream in found {
                let leaf = upstream.leaf();
                let full = upstream.full();
                let canonical = if leaf_counts.get(&leaf).copied().unwrap_or(0) > 1 {
                    full.clone()
                } else {
                    leaf.clone()
                };
                let id = format!("pontoon/{driver_id}/{canonical}");
                let short_id = format!("pontoon/{driver_id}/{leaf}");
                let long_id = format!("pontoon/{driver_id}/{full}");
                let target = driver.target(&upstream);
                let public = PublicModel {
                    id: id.clone(),
                    short_id: short_id.clone(),
                    long_id: long_id.clone(),
                    driver: driver_id.clone(),
                    provider: upstream.provider.clone(),
                    model: upstream.model.clone(),
                    display: upstream.display.clone(),
                    status: base_status,
                    target,
                };

                if seen.insert(id.clone()) {
                    let index = models.len();
                    add_alias(&mut by_alias, &id, index);
                    add_alias(&mut by_alias, &short_id, index);
                    add_alias(&mut by_alias, &long_id, index);
                    if let Some(provider) = &upstream.provider {
                        add_alias(
                            &mut by_alias,
                            &format!("{driver_id}:{provider}/{full}"),
                            index,
                        );
                    } else {
                        add_alias(&mut by_alias, &format!("{driver_id}:{full}"), index);
                    }
                    models.push(public);
                }
            }
        }

        models.sort_by(|a, b| a.id.cmp(&b.id));
        // Sorting invalidates indexes, so rebuild the alias map in one pass.
        by_alias.clear();
        for (index, model) in models.iter().enumerate() {
            add_alias(&mut by_alias, &model.id, index);
            add_alias(&mut by_alias, &model.short_id, index);
            add_alias(&mut by_alias, &model.long_id, index);
            if let Some(provider) = &model.provider {
                add_alias(
                    &mut by_alias,
                    &format!("{}:{provider}/{}", model.driver, model.model),
                    index,
                );
            }
        }

        Cache {
            at: Instant::now(),
            models,
            by_alias,
        }
    }
}

fn add_alias(map: &mut HashMap<String, usize>, key: &str, index: usize) {
    map.entry(key.to_string()).or_insert(index);
}

fn normalize(input: &str) -> String {
    let input = input.trim();
    if input.starts_with("pontoon/") || input.starts_with("oc:") || input.starts_with("kilo:") {
        input.to_string()
    } else {
        format!("pontoon/{input}")
    }
}

#[cfg(test)]
mod tests {
    use super::normalize;

    #[test]
    fn canonical_ids_are_left_alone() {
        assert_eq!(normalize("pontoon/oc/big-pickle"), "pontoon/oc/big-pickle");
    }

    #[test]
    fn short_ids_get_the_prefix() {
        assert_eq!(normalize("oc/big-pickle"), "pontoon/oc/big-pickle");
    }

    #[test]
    fn legacy_ids_are_left_alone() {
        assert_eq!(
            normalize("oc:opencode/big-pickle"),
            "oc:opencode/big-pickle"
        );
        assert_eq!(
            normalize("kilo:kilo/kilo-auto/free"),
            "kilo:kilo/kilo-auto/free"
        );
    }
}
