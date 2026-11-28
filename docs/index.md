---
title: Self-hosted uptime monitoring and observability
hide:
  - navigation
  - toc
---

<div class="rp-hero" markdown>

<img class="rp-logo" src="assets/logo.svg" alt="Rampart logo" />

# Uptime monitoring and observability in one self-hosted binary

<p class="rp-tagline">Status pages, alerting and on-call, plus error tracking, traces,
logs and RUM. One Rust binary, no SaaS, zero telemetry. An open-source
alternative to Uptime Kuma, Pingdom, Sentry and Datadog.</p>

[Get started](SETUP.md){ .md-button .md-button--primary }
[First-run walkthrough](WALKTHROUGH.md){ .md-button }
[:fontawesome-brands-github: GitHub](https://github.com/penpalabs/rampart){ .md-button }

</div>

<div class="rp-hero-shot" markdown>
![Rampart dashboard](assets/dashboard.png#only-light){ .rp-shot }
![Rampart dashboard, dark theme](assets/dashboard-dark.png#only-dark){ .rp-shot }
</div>

## Why Rampart

<div class="grid cards" markdown>

-   :material-heart-pulse:{ .lg .middle } __Uptime monitoring__

    ---

    42 probe kinds: HTTP, TCP, DNS, TLS, databases, message brokers,
    multi-step synthetics and more, with dependency-aware alerting.

    [:octicons-arrow-right-24: Install & setup](SETUP.md)

-   :material-bug-outline:{ .lg .middle } __Error tracking__

    ---

    Point your existing **Sentry** SDKs at Rampart. Issues group by
    fingerprint, with new and regressed alerts.

    [:octicons-arrow-right-24: Error tracking](design/ERROR-TRACKING.md)

-   :material-transit-connection-variant:{ .lg .middle } __Traces, logs & RUM__

    ---

    **OpenTelemetry** traces and logs, Core Web Vitals and profiling,
    correlated across tiers. No proprietary agent.

    [:octicons-arrow-right-24: Traces / APM](design/TRACES.md)

-   :material-bell-ring-outline:{ .lg .middle } __Alerting & on-call__

    ---

    129 notification channels, escalation policies, on-call rotations,
    SLOs and error budgets.

    [:octicons-arrow-right-24: Escalation policies](ESCALATIONS.md)

-   :material-web:{ .lg .middle } __Status pages__

    ---

    Public status pages with incidents and maintenance windows, served by
    the same binary.

    [:octicons-arrow-right-24: First-run walkthrough](WALKTHROUGH.md)

-   :material-shield-lock-outline:{ .lg .middle } __Yours to run__

    ---

    Postgres, MySQL or SQLite. SSO, 2FA, encrypted secrets, audit log.
    AGPL-3.0, and nothing phones home.

    [:octicons-arrow-right-24: Architecture](ARCHITECTURE.md)

</div>

## The tiers

| Tier | What it does | Wire format |
| :--- | :--- | :--- |
| [Uptime monitoring](SETUP.md) | 42 probe kinds (HTTP, DBs, banner protocols, messaging, …), status pages, dependency-aware alerting. | native |
| [Error tracking](design/ERROR-TRACKING.md) | DSN-keyed ingest, group-by-fingerprint issues, new/regressed alerts. | **Sentry** SDKs |
| [Traces / APM](design/TRACES.md) | Span ingest, per-trace waterfall, service dependency map. | **OpenTelemetry** OTLP |
| [Logs](design/LOGS.md) | Severity/service filtering, full-text search, trace correlation. | **OpenTelemetry** OTLP |
| [RUM](design/RUM.md) | Core Web Vitals (p75) + browser JS-error capture into the error tier. | drop-in `<script>` |

## A look around

<div class="grid cards" markdown>

-   __Traces__

    ![Traces](assets/screenshots/13-traces.png)

-   __Trace waterfall__

    ![Trace waterfall](assets/screenshots/14-trace-waterfall.png)

-   __Logs__

    ![Logs](assets/screenshots/16-logs.png)

-   __Error tracking__

    ![Errors](assets/screenshots/12-errors.png)

-   __RUM: Web Vitals__

    ![RUM](assets/screenshots/17-rum.png)

-   __Dark mode__

    ![Dashboard, dark theme](assets/screenshots/11-dashboard-dark.png)

</div>

## Run it

```bash
git clone https://github.com/penpalabs/rampart.git
cd rampart
docker compose up -d
# open http://localhost:3000 — first visit creates the admin account
```

See [Install & setup](SETUP.md) for production (TLS, reverse proxy, backups),
the single-binary path and [Kubernetes](KUBERNETES.md).

## Design principles

- **One binary.** Frontend embedded via `rust-embed`; no Node runtime on the host.
- **Pluggable backing store.** Postgres (default + reference), MySQL/MariaDB, or single-file SQLite, chosen by the `DATABASE_URL` scheme.
- **Open wire formats.** OpenTelemetry + Sentry in, 129 channels out. No lock-in.
- **Multi-tenant when you want it.** [Organizations](MULTITENANCY.md) with per-org RBAC + optional Postgres row-level security; or run it single-org and ignore the whole thing.
- **Zero telemetry.** Nothing phones home.

See [Architecture](ARCHITECTURE.md) for the rationale, and
[CONTRIBUTING](https://github.com/penpalabs/rampart/blob/main/CONTRIBUTING.md) for
what is and isn't in scope.
