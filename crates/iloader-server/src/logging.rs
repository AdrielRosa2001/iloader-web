//! Streams tracing events to the web UI as `log-record` events
//! (port of the Tauri `FrontendLoggingLayer`).

use iloader_core::EventSink;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tracing_subscriber::layer::Context;
use tracing_subscriber::{Layer, registry::LookupSpan};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtendedLogRecord {
    pub level: u8,
    pub message: String,
    pub target: Option<String>,
    pub timestamp: String,
}

pub struct FrontendLoggingLayer {
    sink: Arc<dyn EventSink>,
}

impl FrontendLoggingLayer {
    pub fn new(sink: Arc<dyn EventSink>) -> Self {
        Self { sink }
    }
}

impl<S> Layer<S> for FrontendLoggingLayer
where
    S: tracing::Subscriber + for<'a> LookupSpan<'a>,
{
    fn on_event(&self, event: &tracing::Event<'_>, _ctx: Context<'_, S>) {
        use tracing::field::Visit;

        let metadata = event.metadata();
        let level = match *metadata.level() {
            tracing::Level::TRACE => 1u8,
            tracing::Level::DEBUG => 2u8,
            tracing::Level::INFO => 3u8,
            tracing::Level::WARN => 4u8,
            tracing::Level::ERROR => 5u8,
        };

        let target = metadata.target().to_string();

        struct EventVisitor {
            message: String,
            fields: Vec<String>,
        }

        impl EventVisitor {
            fn push_field(&mut self, field: &tracing::field::Field, value: String) {
                if field.name() == "message" {
                    self.message = value;
                } else {
                    self.fields.push(format!("{}={}", field.name(), value));
                }
            }
        }

        impl Visit for EventVisitor {
            fn record_i64(&mut self, field: &tracing::field::Field, value: i64) {
                self.push_field(field, value.to_string());
            }

            fn record_u64(&mut self, field: &tracing::field::Field, value: u64) {
                self.push_field(field, value.to_string());
            }

            fn record_bool(&mut self, field: &tracing::field::Field, value: bool) {
                self.push_field(field, value.to_string());
            }

            fn record_str(&mut self, field: &tracing::field::Field, value: &str) {
                self.push_field(field, value.to_string());
            }

            fn record_debug(&mut self, field: &tracing::field::Field, value: &dyn std::fmt::Debug) {
                self.push_field(field, format!("{:?}", value));
            }
        }

        let mut visitor = EventVisitor {
            message: String::new(),
            fields: Vec::new(),
        };
        event.record(&mut visitor);

        let message = if visitor.fields.is_empty() {
            visitor.message
        } else {
            format!("{} ({})", visitor.message, visitor.fields.join(", "))
        };
        let message = truncate_for_ui(message);

        let timestamp = chrono::Local::now()
            .format("%Y-%m-%d %H:%M:%S%.3f")
            .to_string();

        let record = ExtendedLogRecord {
            level,
            message,
            target: Some(target),
            timestamp,
        };

        if let Ok(v) = serde_json::to_value(&record) {
            self.sink.emit("log-record", v);
        }
    }
}

/// Longest log message sent to the UI. Debug logs can dump whole plists
/// (installation_proxy's app list is ~700 KB), which clog the WebSocket and
/// delay the operation events queued behind them. The log file keeps them whole.
const UI_MESSAGE_MAX: usize = 16 * 1024;

fn truncate_for_ui(mut message: String) -> String {
    if message.len() <= UI_MESSAGE_MAX {
        return message;
    }
    let total = message.len();
    let mut cut = UI_MESSAGE_MAX;
    while !message.is_char_boundary(cut) {
        cut -= 1;
    }
    message.truncate(cut);
    message.push_str(&format!("… [truncated, {total} bytes; full text in the server log file]"));
    message
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_long_messages_on_char_boundary() {
        assert_eq!(truncate_for_ui("short".into()), "short");
        let long = "é".repeat(UI_MESSAGE_MAX); // 2 bytes each
        let out = truncate_for_ui(long);
        assert!(out.len() < UI_MESSAGE_MAX + 100);
        assert!(out.contains("truncated"));
    }
}
