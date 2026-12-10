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
        let _ = tracing_subscriber::registry().with(filter).with(fmt).try_init();
        return Telemetry(None);
    };
    match build(endpoint.trim_end_matches('/')) {
        Ok((tp, mp, lp)) => {
            opentelemetry::global::set_meter_provider(mp.clone());
            let tracer = tp.tracer("foliolum-api");
            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(fmt)
                .with(tracing_opentelemetry::OpenTelemetryLayer::new(tracer))
                .with(OpenTelemetryTracingBridge::new(&lp))
                .try_init();
            Telemetry(Some((tp, mp, lp)))
        }
        Err(e) => {
            let _ = tracing_subscriber::registry().with(filter).with(fmt).try_init();
            tracing::warn!("telemetry is off: {e}");
            Telemetry(None)
        }
    }
}

/// One server span per request, with the route template and response status as attributes: the
/// alert rules in scripts/signoz read them (and skip /api/health and /api/ready). Spans exist only
/// when `traced`, so the logs are unchanged without telemetry.
pub fn trace_requests<S: Clone + Send + Sync + 'static>(router: axum::Router<S>, traced: bool) -> axum::Router<S> {
    router.layer(
        tower_http::trace::TraceLayer::new_for_http()
            .make_span_with(move |req: &axum::http::Request<_>| {
                if !traced {
                    return tracing::Span::none();
                }
                let route = req.extensions().get::<axum::extract::MatchedPath>().map_or("unmatched", |m| m.as_str());
                tracing::info_span!("request", otel.kind = "server", http.request.method = %req.method(), http.route = route, http.response.status_code = tracing::field::Empty)
            })
            .on_response(|res: &axum::http::Response<_>, _latency: std::time::Duration, span: &tracing::Span| {
                span.record("http.response.status_code", i64::from(res.status().as_u16()));
            })
            .on_failure(()),
    )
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
