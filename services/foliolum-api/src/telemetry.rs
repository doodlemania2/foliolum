//! OpenTelemetry for foliolum-api: traces, metrics and logs over HTTP/protobuf.
//!
//! Inert unless `OTEL_EXPORTER_OTLP_ENDPOINT` is set (the exporters also read
//! `OTEL_EXPORTER_OTLP_HEADERS` for the relay key). `service.name` is `foliolum-api` and
//! `deployment.environment` comes from `DEPLOYMENT_ENVIRONMENT` (default `production`).
use opentelemetry::KeyValue;
use opentelemetry::trace::TracerProvider as _;
use opentelemetry_appender_tracing::layer::OpenTelemetryTracingBridge;
use opentelemetry_otlp::{LogExporter, MetricExporter, SpanExporter, WithExportConfig};
use opentelemetry_sdk::Resource;
use opentelemetry_sdk::logs::SdkLoggerProvider;
use opentelemetry_sdk::metrics::SdkMeterProvider;
use opentelemetry_sdk::trace::SdkTracerProvider;
use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

/// Providers to flush on shutdown; `None` when telemetry is off.
pub struct Telemetry(Option<(SdkTracerProvider, SdkMeterProvider, SdkLoggerProvider)>);

/// True when an OTLP endpoint is configured.
pub fn enabled(endpoint: Option<&str>) -> bool {
    endpoint.is_some_and(|e| !e.trim().is_empty())
}

fn resource() -> Resource {
    let env = std::env::var("DEPLOYMENT_ENVIRONMENT").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "production".into());
    Resource::builder().with_service_name("foliolum-api").with_attributes([KeyValue::new("deployment.environment", env)]).build()
}

/// Set up logging first, with OTel layered on when configured.
pub fn init() -> Telemetry {
    init_with(std::env::var("OTEL_EXPORTER_OTLP_ENDPOINT").ok().as_deref())
}

/// `init` with the endpoint given (the headers still come from `OTEL_EXPORTER_OTLP_HEADERS`).
pub fn init_with(endpoint: Option<&str>) -> Telemetry {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let fmt = tracing_subscriber::fmt::layer();
    let Some(endpoint) = endpoint.filter(|e| enabled(Some(e))) else {
        tracing_subscriber::registry().with(filter).with(fmt).init();
        return Telemetry(None);
    };
    match build(endpoint.trim_end_matches('/')) {
        Ok((tp, mp, lp)) => {
            opentelemetry::global::set_meter_provider(mp.clone());
            let tracer = tp.tracer("foliolum-api");
            tracing_subscriber::registry()
                .with(filter)
                .with(fmt)
                .with(tracing_opentelemetry::OpenTelemetryLayer::new(tracer))
                .with(OpenTelemetryTracingBridge::new(&lp))
                .init();
            Telemetry(Some((tp, mp, lp)))
        }
        Err(e) => {
            tracing_subscriber::registry().with(filter).with(fmt).init();
            tracing::warn!("telemetry is off: {e}");
            Telemetry(None)
        }
    }
}

type Providers = (SdkTracerProvider, SdkMeterProvider, SdkLoggerProvider);

fn build(endpoint: &str) -> Result<Providers, Box<dyn std::error::Error>> {
    let tp = SdkTracerProvider::builder()
        .with_resource(resource())
        .with_batch_exporter(SpanExporter::builder().with_http().with_endpoint(format!("{endpoint}/v1/traces")).build()?)
        .build();
    let mp = SdkMeterProvider::builder()
        .with_resource(resource())
        .with_periodic_exporter(MetricExporter::builder().with_http().with_endpoint(format!("{endpoint}/v1/metrics")).build()?)
        .build();
    let lp = SdkLoggerProvider::builder()
        .with_resource(resource())
        .with_batch_exporter(LogExporter::builder().with_http().with_endpoint(format!("{endpoint}/v1/logs")).build()?)
        .build();
    Ok((tp, mp, lp))
}

impl Telemetry {
    /// Flush what is buffered; call before the process exits.
    pub fn shutdown(self) {
        if let Some((tp, mp, lp)) = self.0 {
            let _ = tp.shutdown();
            let _ = mp.shutdown();
            let _ = lp.shutdown();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::enabled;

    #[test]
    fn off_without_an_endpoint() {
        assert!(!enabled(None));
        assert!(!enabled(Some("  ")));
    }

    #[test]
    fn on_with_an_endpoint() {
        assert!(enabled(Some("https://otlp.thedoodleproject.net")));
    }
}
