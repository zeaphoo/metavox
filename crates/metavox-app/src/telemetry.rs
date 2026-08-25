//! Client telemetry — mirrors MC's `TelemetryManager` + `ClientTelemetryManager`
//! with the user-facing consent gate.
//!
//! MC collects telemetry events (`session_start`, `world_load`, `player_death`,
//! …) and sends them to Mojang. This engine never sends anything over the
//! network: events are recorded locally (only while the user has telemetry
//! enabled in Options) and logged at `drain()`.

use std::collections::HashMap;

/// One recorded telemetry event (MC `TelemetryEventInstance` subset).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TelemetryEvent {
    /// MC telemetry event id, e.g. `"world_load"`.
    pub id: String,
    /// MC property map (`TelemetryProperty` name → value).
    pub properties: HashMap<String, String>,
    /// Unix timestamp (seconds) when the event was recorded.
    pub time: u64,
}

impl TelemetryEvent {
    fn new(id: &str, properties: HashMap<String, String>) -> Self {
        let time = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        Self {
            id: id.to_string(),
            properties,
            time,
        }
    }
}

/// Client-side telemetry recorder — MC `TelemetryManager` (the engine's events
/// are only logged locally, never transmitted).
#[derive(Clone, Debug)]
pub struct Telemetry {
    /// MC `ClientTelemetryManager.telemetryOptInExtra` — the user's consent.
    enabled: bool,
    /// Recorded-but-not-yet-drained events.
    events: Vec<TelemetryEvent>,
}

impl Default for Telemetry {
    fn default() -> Self {
        Self::new()
    }
}

impl Telemetry {
    pub fn new() -> Self {
        Self {
            enabled: true,
            events: Vec::new(),
        }
    }

    /// Whether telemetry recording is currently enabled.
    pub fn enabled(&self) -> bool {
        self.enabled
    }

    /// Set the consent state (MC's telemetry opt-in toggle in Options).
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Record an event with the given property map. No-op while disabled
    /// (MC's `TelemetryManager` gates sending on the opt-in flag).
    pub fn record(&mut self, id: &str, properties: HashMap<String, String>) {
        if !self.enabled {
            return;
        }
        self.events.push(TelemetryEvent::new(id, properties));
    }

    /// Record an event with a single property.
    pub fn record_prop(&mut self, id: &str, key: &str, value: impl Into<String>) {
        if !self.enabled {
            return;
        }
        let mut props = HashMap::new();
        props.insert(key.to_string(), value.into());
        self.record(id, props);
    }

    /// Accept a fully-formed event (e.g. recorded server-side and drained
    /// through the snapshot). Still gated on the consent flag.
    pub fn push(&mut self, ev: TelemetryEvent) {
        if !self.enabled {
            return;
        }
        self.events.push(ev);
    }

    /// Take all recorded events. MC sends them to Mojang over the network
    /// (and deletes them); the engine logs them locally instead — 1:1
    /// semantics, minus the network.
    pub fn drain(&mut self) -> Vec<TelemetryEvent> {
        let events = std::mem::take(&mut self.events);
        for ev in &events {
            let props: Vec<String> = ev
                .properties
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            tracing::info!(
                "telemetry event '{}' at {}: {}",
                ev.id,
                ev.time,
                props.join(", ")
            );
        }
        events
    }

    /// A snapshot of the recorded events without draining them — used by the
    /// telemetry screen (MC `TelemetryEventSender` debug list) so the table
    /// can be rendered while the recorder keeps its buffer.
    pub fn events_snapshot(&self) -> Vec<TelemetryEvent> {
        self.events.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disabled_telemetry_records_nothing() {
        let mut t = Telemetry::new();
        t.set_enabled(false);
        t.record_prop("world_load", "seed", "42");
        assert!(t.drain().is_empty());
    }

    #[test]
    fn record_and_drain_roundtrip() {
        let mut t = Telemetry::new();
        t.record_prop("world_load", "seed", "42");
        t.record("session_start", HashMap::new());
        let events = t.drain();
        assert_eq!(events.len(), 2);
        assert_eq!(events[0].id, "world_load");
        assert_eq!(events[0].properties["seed"], "42");
        assert!(t.drain().is_empty());
    }
}
