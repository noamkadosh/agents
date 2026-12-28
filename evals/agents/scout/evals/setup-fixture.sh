#!/usr/bin/env bash
# Usage: setup-fixture.sh <dir>
# Builds the parcel-shipping repo the lookups run in, at <dir>/repo, with a reproducible commit.
set -euo pipefail

mkdir -p "$1"
repo=$(cd "$1" && pwd)/repo
rm -rf "$repo"
mkdir "$repo"
cd "$repo"
umask 022

f() {
  mkdir -p "$(dirname "$1")"
  cat >"$1"
}

f README.md <<'EOF'
# Harbor

Parcel booking and tracking.

- `services/api` - TypeScript HTTP API
- `services/worker` - Python background worker
- `web` - storefront
- `packages/money` - shared money helpers
- `db/migrations` - schema
- `config`, `deploy` - runtime settings
EOF

f .gitignore <<'EOF'
node_modules/
__pycache__/
.env
EOF

f .env.example <<'EOF'
DATABASE_URL=postgres://harbor:harbor@localhost:5432/harbor
PAYMENT_WEBHOOK_SECRET=change-me
CARRIER_WEBHOOK_SECRET=change-me
WORKER_ENV=development
EOF

f package.json <<'EOF'
{
  "name": "harbor",
  "private": true,
  "workspaces": ["services/api", "web", "packages/*"]
}
EOF

f docs/architecture.md <<'EOF'
# Architecture

The API writes to Postgres and publishes domain events. Slow work goes on a queue that the
worker drains. Request rate limiting happens in the API, per client.
EOF

f docs/webhooks.md <<'EOF'
# Webhooks

The payment provider signs each delivery with the shared secret in `PAYMENT_WEBHOOK_SECRET`.
Carriers use `CARRIER_WEBHOOK_SECRET`. Use `scripts/send-test-webhook.sh` to try one locally.
EOF

f docs/events.md <<'EOF'
# Events

| Event              | Meaning                        |
| ------------------ | ------------------------------ |
| order.created      | A booking was accepted         |
| order.cancelled    | A booking will not be shipped  |
| shipment.cancelled | A carrier dropped a shipment   |
EOF

f docs/runbook.md <<'EOF'
# Runbook

Jobs that keep failing end up in the dead letter table. Check the worker logs, fix the cause,
then requeue them with `python -m worker.replay`.
EOF

# --- database ---------------------------------------------------------------

i=1
for t in customers addresses orders; do
  f "db/migrations/000${i}_create_${t}.sql" <<EOF
CREATE TABLE $t (
  id uuid PRIMARY KEY,
  created_at timestamptz NOT NULL DEFAULT now()
);
EOF
  i=$((i + 1))
done

f db/migrations/0004_create_shipment_events.sql <<'EOF'
CREATE TABLE shipment_events (
  id uuid PRIMARY KEY,
  shipment_id uuid NOT NULL,
  kind text NOT NULL,
  occurred_at timestamptz
);
EOF

f db/migrations/0005_create_carriers.sql <<'EOF'
CREATE TABLE carriers (
  id uuid PRIMARY KEY,
  name text NOT NULL
);
EOF

f db/migrations/0006_create_depots.sql <<'EOF'
CREATE TABLE depots (
  id uuid PRIMARY KEY,
  city text NOT NULL
);
EOF

f db/migrations/0007_create_dead_letters.sql <<'EOF'
CREATE TABLE dead_letters (
  id bigserial PRIMARY KEY,
  payload jsonb NOT NULL
);
EOF

f db/migrations/0008_add_order_reference.sql <<'EOF'
ALTER TABLE orders ADD COLUMN reference text;
EOF

f db/migrations/0009_add_event_source.sql <<'EOF'
-- Scans now arrive from depots as well as carriers.
ALTER TABLE shipment_events
  ADD COLUMN source text NOT NULL DEFAULT 'carrier';
EOF

f db/migrations/0010_add_depot_capacity.sql <<'EOF'
ALTER TABLE depots ADD COLUMN capacity integer;
EOF

f db/migrations/0011_create_event_archive.sql <<'EOF'
CREATE TABLE shipment_events_archive (LIKE shipment_events INCLUDING ALL);
ALTER TABLE shipment_events_archive ADD COLUMN archived_at timestamptz;
EOF

f db/migrations/0012_add_carrier_code.sql <<'EOF'
ALTER TABLE carriers ADD COLUMN code text;
EOF

f db/migrations/0013_require_event_time.sql <<'EOF'
UPDATE shipment_events SET occurred_at = now() WHERE occurred_at IS NULL;

alter table if exists public.shipment_events
  alter column occurred_at set not null;
EOF

# --- money package ----------------------------------------------------------

f packages/money/package.json <<'EOF'
{ "name": "@harbor/money", "private": true, "main": "src/index.ts" }
EOF

f packages/money/src/format.ts <<'EOF'
export function formatMinorUnits(amount: number, currency: string): string {
  return new Intl.NumberFormat("en", { style: "currency", currency }).format(amount / 100);
}
EOF

f packages/money/src/range.ts <<'EOF'
import { formatMinorUnits } from "./format";

export function formatMoneyRange(low: number, high: number, currency: string): string {
  return `${formatMinorUnits(low, currency)} to ${formatMinorUnits(high, currency)}`;
}
EOF

f packages/money/src/add.ts <<'EOF'
export const addMinor = (...amounts: number[]) => amounts.reduce((a, b) => a + b, 0);
EOF

f packages/money/src/index.ts <<'EOF'
export { formatMinorUnits as formatMoney } from "./format";
export { formatMoneyRange } from "./range";
export { addMinor } from "./add";
EOF

f packages/money/test/format.test.ts <<'EOF'
import { formatMinorUnits } from "../src/format";

test("formats cents", () => {
  expect(formatMinorUnits(1250, "USD")).toBe("$12.50");
});
EOF

# --- api --------------------------------------------------------------------

f services/api/package.json <<'EOF'
{ "name": "@harbor/api", "private": true, "scripts": { "test": "jest" } }
EOF

f services/api/src/server.ts <<'EOF'
import { RateLimiter } from "./http/rateLimiter";
import { CarrierRateLimiter } from "./http/carrierRateLimiter";
import { router } from "./http/router";
import "./notifications/subscribers";
import "./analytics/subscribers";

const publicLimiter = new RateLimiter({ perMinute: 120 });
const carrierLimiter = new CarrierRateLimiter(30);

export function start(port: number) {
  router.use((req) => publicLimiter.check(req.clientId));
  router.use((req) => carrierLimiter.check(req.clientId));
  router.listen(port);
}
EOF

f services/api/src/http/router.ts <<'EOF'
export type Request = { clientId: string; body: any; params: Record<string, string>; headers: Record<string, string> };
export type Handler = (req: Request) => unknown;

const routes = new Map<string, Handler>();

export const router = {
  use(_handler: Handler) {},
  get: (path: string, handler: Handler) => routes.set(`GET ${path}`, handler),
  post: (path: string, handler: Handler) => routes.set(`POST ${path}`, handler),
  listen(_port: number) {},
};
EOF

f services/api/src/http/errors.ts <<'EOF'
export class NotFoundError extends Error {}
export class SignatureError extends Error {}
export class RateLimitError extends Error {}
EOF

f services/api/src/http/rateLimiter.ts <<'EOF'
import { RateLimitError } from "./errors";

export type RateLimiterStats = { allowed: number; rejected: number };

export class RateLimiter {
  private hits = new Map<string, number>();

  constructor(private options: { perMinute: number }) {}

  check(key: string) {
    const count = (this.hits.get(key) ?? 0) + 1;
    this.hits.set(key, count);
    if (count > this.options.perMinute) throw new RateLimitError(key);
  }
}
EOF

f services/api/src/http/carrierRateLimiter.ts <<'EOF'
import { RateLimitError } from "./errors";

export class CarrierRateLimiter {
  private used = 0;

  constructor(private budget: number) {}

  check(carrier: string) {
    if (++this.used > this.budget) throw new RateLimitError(carrier);
  }
}
EOF

f services/api/src/routes/auth.ts <<'EOF'
import { router } from "../http/router";
import { RateLimiter } from "../http/rateLimiter";
import { sessions } from "../repos/sessions";

// Sign-in gets a much tighter budget than the rest of the API.
const loginLimiter = new RateLimiter({ perMinute: 5 });

router.post("/login", (req) => {
  loginLimiter.check(req.clientId);
  return sessions.create(req.body.email);
});
EOF

f services/api/test/rateLimiter.test.ts <<'EOF'
import { RateLimiter } from "../src/http/rateLimiter";

test("rejects the call over the limit", () => {
  const limiter = new RateLimiter({ perMinute: 1 });
  limiter.check("a");
  expect(() => limiter.check("a")).toThrow();
});
EOF

f services/api/src/repos/sessions.ts <<'EOF'
export const sessions = {
  create: (email: string) => ({ email, token: crypto.randomUUID() }),
};
EOF

f services/api/src/repos/orders.ts <<'EOF'
export type Order = { id: string; email: string; totalMinor: number; currency: string };

const rows = new Map<string, Order>();

export const orders = {
  find: (id: string) => rows.get(id)!,
  findMany: (ids: string[]) => ids.map((id) => rows.get(id)!),
  save: (order: Order) => rows.set(order.id, order),
};
EOF

f services/api/src/events/bus.ts <<'EOF'
type Listener = (payload: unknown) => void;

const listeners = new Map<string, Listener[]>();

export const bus = {
  publish(topic: string, payload: unknown) {
    for (const listener of listeners.get(topic) ?? []) listener(payload);
  },
  subscribe(topic: string, listener: Listener) {
    listeners.set(topic, [...(listeners.get(topic) ?? []), listener]);
  },
};
EOF

f services/api/src/events/topics.ts <<'EOF'
export const Topics = {
  ORDER_CREATED: "order.created",
  ORDER_CANCELLED: "order.cancelled",
  SHIPMENT_CANCELLED: "shipment.cancelled",
} as const;
EOF

f services/api/src/events/orderEvents.ts <<'EOF'
import { bus } from "./bus";
import type { Order } from "../repos/orders";

export type OrderChange = "created" | "cancelled" | "fulfilled";

export function emitOrderEvent(order: Order, change: OrderChange) {
  bus.publish(`order.${change}`, { orderId: order.id });
}
EOF

f services/api/src/routes/orders.ts <<'EOF'
import { router } from "../http/router";
import { orders } from "../repos/orders";
import { emitOrderEvent } from "../events/orderEvents";
import { enqueue } from "../jobs/enqueue";
import { JobType } from "../jobs/types";

router.post("/orders", (req) => {
  orders.save(req.body);
  emitOrderEvent(req.body, "created");
  enqueue(JobType.AddressVerify, { orderId: req.body.id });
});

router.post("/orders/:id/cancel", (req) => {
  const order = orders.find(req.params.id);
  emitOrderEvent(order, "cancelled");
  return { ok: true };
});

router.post("/orders/:id/ship", (req) => {
  const order = orders.find(req.params.id);
  enqueue(JobType.LabelGenerate, { orderId: order.id });
  emitOrderEvent(order, "fulfilled");
});
EOF

f services/api/src/routes/admin.ts <<'EOF'
import { router } from "../http/router";
import { orders } from "../repos/orders";
import { emitOrderEvent } from "../events/orderEvents";
import { enqueue } from "../jobs/enqueue";
import { JobType } from "../jobs/types";

router.post("/admin/orders/bulk-cancel", (req) => {
  for (const order of orders.findMany(req.body.ids)) {
    emitOrderEvent(order, "cancelled");
  }
});

router.post("/admin/manifests", (req) => enqueue(JobType.ManifestExport, { day: req.body.day }));
EOF

f services/api/src/routes/shipments.ts <<'EOF'
import { router } from "../http/router";
import { bus } from "../events/bus";
import { Topics } from "../events/topics";

router.post("/shipments/:id/drop", (req) => {
  bus.publish(Topics.SHIPMENT_CANCELLED, { shipmentId: req.params.id });
});
EOF

f services/api/src/routes/returns.ts <<'EOF'
import { router } from "../http/router";
import { enqueue } from "../jobs/enqueue";
import { JobType } from "../jobs/types";

router.post("/returns", (req) => enqueue(JobType.ReturnNotify, { orderId: req.body.orderId }));
EOF

f services/api/src/payments/failureHandler.ts <<'EOF'
import { bus } from "../events/bus";
import { Topics } from "../events/topics";

export function onPaymentFailed(orderId: string, attempts: number) {
  if (attempts < 3) return;
  bus.publish(Topics.ORDER_CANCELLED, { orderId, reason: "payment" });
}
EOF

f services/api/src/payments/invoicing.ts <<'EOF'
import { enqueue } from "../jobs/enqueue";
import { JobType } from "../jobs/types";

export function closeMonth(customerIds: string[]) {
  for (const customerId of customerIds) enqueue(JobType.InvoiceRender, { customerId });
}
EOF

f services/api/src/notifications/subscribers.ts <<'EOF'
import { bus } from "../events/bus";
import { Topics } from "../events/topics";
import { sendReceipt } from "../email/receipt";

bus.subscribe(Topics.ORDER_CREATED, sendReceipt);
bus.subscribe(Topics.ORDER_CANCELLED, (payload) => console.log("notify cancel", payload));
EOF

f services/api/src/analytics/subscribers.ts <<'EOF'
import { bus } from "../events/bus";

const counts: Record<string, number> = {};

for (const topic of ["order.created", "order.cancelled"]) {
  bus.subscribe(topic, () => (counts[topic] = (counts[topic] ?? 0) + 1));
}
EOF

f services/api/src/email/receipt.ts <<'EOF'
import * as money from "@harbor/money";
import { orders } from "../repos/orders";

export function sendReceipt(payload: any) {
  const order = orders.find(payload.orderId);
  const total = money.formatMoney(order.totalMinor, order.currency);
  console.log(`to ${order.email}: you paid ${total}`);
}
EOF

f services/api/src/reports/payout.ts <<'EOF'
import { addMinor, formatMoney } from "@harbor/money";

const display = formatMoney;

export function payoutLine(carrier: string, fees: number[]) {
  return `${carrier}: ${display(addMinor(...fees), "USD")}`;
}
EOF

f services/api/src/routes/paymentWebhook.ts <<'EOF'
import { createHmac } from "node:crypto";
import { router } from "../http/router";
import { SignatureError } from "../http/errors";
import { onPaymentFailed } from "../payments/failureHandler";

router.post("/webhooks/payment", (req) => {
  const secret = process.env.PAYMENT_WEBHOOK_SECRET ?? "";
  const expected = createHmac("sha256", secret).update(JSON.stringify(req.body)).digest("hex");
  if (req.headers["x-signature"] !== expected) throw new SignatureError();
  if (req.body.type === "failed") onPaymentFailed(req.body.orderId, req.body.attempts);
});
EOF

f services/api/src/routes/carrierWebhook.ts <<'EOF'
import { router } from "../http/router";
import { SignatureError } from "../http/errors";

router.post("/webhooks/carrier", (req) => {
  if (req.headers["x-token"] !== process.env.CARRIER_WEBHOOK_SECRET) throw new SignatureError();
});
EOF

f services/api/src/jobs/types.ts <<'EOF'
export enum JobType {
  LabelGenerate = "label.generate",
  InvoiceRender = "invoice.render",
  ManifestExport = "manifest.export",
  AddressVerify = "address.verify",
  ReturnNotify = "return.notify",
}
EOF

f services/api/src/jobs/enqueue.ts <<'EOF'
import type { JobType } from "./types";

const queue: { type: JobType; payload: unknown }[] = [];

export function enqueue(type: JobType, payload: unknown) {
  queue.push({ type, payload });
}
EOF

# --- worker -----------------------------------------------------------------

f services/worker/pyproject.toml <<'EOF'
[project]
name = "harbor-worker"
version = "0.4.0"
dependencies = ["pyyaml==6.0.2"]
EOF

f services/worker/worker/__init__.py </dev/null
f services/worker/worker/jobs/__init__.py </dev/null

f services/worker/worker/settings.py <<'EOF'
import os
from dataclasses import dataclass
from pathlib import Path

import yaml

CONFIG_DIR = Path(__file__).resolve().parents[3] / "config"


@dataclass(frozen=True)
class Settings:
    retry_limit: int
    webhook_retry_limit: int
    batch_size: int


def _read(name):
    path = CONFIG_DIR / name
    return yaml.safe_load(path.read_text()) if path.exists() else {}


def load(env=os.environ):
    base = _read("worker.yaml")
    overlay = _read(f"worker.{env.get('WORKER_ENV', 'development')}.yaml")
    merged = {key: {**base.get(key, {}), **overlay.get(key, {})} for key in {*base, *overlay}}
    dispatch, webhooks = merged["dispatch"], merged["webhooks"]
    return Settings(
        retry_limit=int(env.get("WORKER_DISPATCH_MAX_ATTEMPTS", dispatch["max_attempts"])),
        webhook_retry_limit=int(webhooks["max_attempts"]),
        batch_size=int(dispatch["batch_size"]),
    )


settings = load()
EOF

f services/worker/worker/dispatcher.py <<'EOF'
from worker import dead_letter, registry
from worker.settings import settings


def run(job):
    handler = registry.resolve(job["type"])
    attempt = 0
    while True:
        attempt += 1
        try:
            return handler(job["payload"])
        except Exception as error:
            if attempt >= settings.retry_limit:
                return dead_letter.park(job, error)


def drain(queue):
    for job in queue[: settings.batch_size]:
        run(job)
EOF

f services/worker/worker/dead_letter.py <<'EOF'
import logging

from worker.settings import settings

log = logging.getLogger(__name__)
parked = []


def park(job, error):
    log.error("gave up on %s after %d tries: %s", job["type"], settings.retry_limit, error)
    parked.append(job)
EOF

f services/worker/worker/webhooks.py <<'EOF'
from worker.settings import settings


def deliver(send, body):
    for _ in range(settings.webhook_retry_limit):
        if send(body):
            return True
    return False
EOF

f services/worker/worker/events.py <<'EOF'
sent = []


def name(entity, change):
    return f"{entity}.{change}"


def publish(topic, payload):
    sent.append((topic, payload))
EOF

f services/worker/worker/replay.py <<'EOF'
import hashlib
import hmac
import json
import os

from worker import dead_letter, dispatcher


def sign(body):
    key = os.environ["PAYMENT_WEBHOOK_SECRET"].encode()
    return hmac.new(key, json.dumps(body).encode(), hashlib.sha256).hexdigest()


if __name__ == "__main__":
    for job in list(dead_letter.parked):
        dispatcher.run({**job, "signature": sign(job["payload"])})
EOF

f services/worker/worker/registry.py <<'EOF'
import importlib
import pkgutil

from worker import jobs

_handlers = {}

# Names the API still sends that have since moved on this side.
ALIASES = {
    "invoice.render": "billing.pdf",
}


def register(name, handler):
    _handlers[name] = handler


def job(name):
    def decorate(handler):
        register(name, handler)
        return handler

    return decorate


def resolve(name):
    for module in pkgutil.iter_modules(jobs.__path__):
        importlib.import_module(f"worker.jobs.{module.name}")
    importlib.import_module("worker.registry_manual")
    return _handlers[ALIASES.get(name, name)]
EOF

f services/worker/worker/registry_manual.py <<'EOF'
from worker.jobs import address_check
from worker.registry import register

# address_check is also imported by the CLI, so it stays free of registry side effects.
register("address.verify", address_check.verify_address)
EOF

f services/worker/worker/jobs/label_generate.py <<'EOF'
from worker.registry import job


@job("label.generate")
def handle(payload):
    return f"label for {payload['orderId']}"
EOF

f services/worker/worker/jobs/label_generate_v1.py <<'EOF'
# Kept for reprinting labels issued before the carrier format change.
def handle_legacy(payload):
    return f"old label for {payload['orderId']}"
EOF

f services/worker/worker/jobs/label_reprint.py <<'EOF'
from worker.jobs.label_generate_v1 import handle_legacy
from worker.registry import job


@job("label.reprint")
def reprint(payload):
    return handle_legacy(payload)
EOF

f services/worker/worker/jobs/billing_pdf.py <<'EOF'
from worker.registry import job


@job("billing.pdf")
def render_statement(payload):
    return f"statement for {payload['customerId']}"
EOF

f services/worker/worker/jobs/exports.py <<'EOF'
from worker.registry import job


@job("manifest.export")
def build_manifest(payload):
    return f"manifest for {payload['day']}"
EOF

f services/worker/worker/jobs/address_check.py <<'EOF'
def normalise(line):
    return " ".join(line.split()).title()


def verify_address(payload):
    return normalise(payload.get("address", ""))
EOF

f services/worker/worker/jobs/returns.py <<'EOF'
from worker.registry import job

AREA = "return"


@job(f"{AREA}.notify")
def send_return_notice(payload):
    return f"return notice for {payload['orderId']}"
EOF

f services/worker/worker/jobs/cache_warm.py <<'EOF'
from worker.registry import job


@job("cache.warm")
def warm(payload):
    return payload
EOF

f services/worker/worker/jobs/expire_holds.py <<'EOF'
from worker import events
from worker.registry import job


@job("holds.expire")
def expire(payload):
    for order_id in payload["orderIds"]:
        events.publish(events.name("order", "cancelled"), {"orderId": order_id, "reason": "hold expired"})
EOF

f services/worker/tests/test_dispatcher.py <<'EOF'
from worker import dispatcher


def test_drain_accepts_empty_queue():
    dispatcher.drain([])
EOF

# --- web --------------------------------------------------------------------

f web/package.json <<'EOF'
{ "name": "@harbor/web", "private": true }
EOF

f web/src/i18n.ts <<'EOF'
import en from "../locales/en.json";

export function t(key: string): string {
  const value = key.split(".").reduce<any>((node, part) => node?.[part], en);
  return value ?? key;
}
EOF

locale() {
  f "web/locales/$1.json" <<EOF
{
  "checkout": {
    "title": "$2",
    "error": {
      "card_declined": "$3",
      "expired_card": "$4",
      "generic": "$5"
    }
  },
  "tracking": {
    "title": "$6",
    "status": {
      "in_transit": "$7",
      "delivered": "$8"
    }
  },
  "billing": {
    "title": "$9",
    "error": {
      "card_declined": "${10}",
      "generic": "${11}"
    }
  }
}
EOF
}
locale en "Checkout" "Your card was declined." "Your card has expired." "Something went wrong." \
  "Tracking" "In transit" "Delivered" "Billing" "We could not save that card." "Please try again."
locale es "Pago" "Tu tarjeta fue rechazada." "Tu tarjeta ha caducado." "Algo ha fallado." \
  "Seguimiento" "En camino" "Entregado" "Facturación" "No pudimos guardar la tarjeta." "Inténtalo de nuevo."
locale fr "Paiement" "Votre carte a été refusée." "Votre carte a expiré." "Une erreur est survenue." \
  "Suivi" "En cours" "Livré" "Facturation" "Impossible d'enregistrer la carte." "Veuillez réessayer."

f web/src/checkout/errors.ts <<'EOF'
export type PaymentFailure = { code: "card_declined" | "expired_card" | "generic" };
EOF

f web/src/checkout/PaymentForm.ts <<'EOF'
import { t } from "../i18n";
import type { PaymentFailure } from "./errors";

export function renderFailure(failure: PaymentFailure) {
  return `<p role="alert">${t(`checkout.error.${failure.code}`)}</p>`;
}
EOF

f web/src/checkout/retryBanner.ts <<'EOF'
import { t } from "../i18n";
import type { PaymentFailure } from "./errors";

const SECTION = "checkout";

export function retryBanner({ code }: PaymentFailure) {
  const message = t([SECTION, "error", code].join("."));
  return `<aside>${message}</aside>`;
}
EOF

f web/src/billing/UpdateCard.ts <<'EOF'
import { t } from "../i18n";

export function cardError(code: "card_declined" | "generic") {
  return t(`billing.error.${code}`);
}
EOF

f web/src/tracking/Status.ts <<'EOF'
import { t } from "../i18n";

export const statusLabel = (status: "in_transit" | "delivered") => t(`tracking.status.${status}`);
EOF

f web/src/components/CartSummary.ts <<'EOF'
import { formatMoney } from "@harbor/money";

export function CartSummary(cart: { totalMinor: number; currency: string }) {
  return `<strong>${formatMoney(cart.totalMinor, cart.currency)}</strong>`;
}
EOF

f web/src/components/InvoiceRow.ts <<'EOF'
import { formatMoney as fmt } from "@harbor/money";

export function InvoiceRow(invoice: { number: string; amountMinor: number; currency: string }) {
  return `<tr><td>${invoice.number}</td><td>${fmt(invoice.amountMinor, invoice.currency)}</td></tr>`;
}
EOF

f web/src/legacy/price.ts <<'EOF'
// Gift cards are priced in whole units, unlike everything else.
export function formatMoney(units: number): string {
  return `$${units}`;
}
EOF

f web/src/legacy/giftCard.ts <<'EOF'
import { formatMoney } from "./price";

export const giftCardLabel = (units: number) => `Gift card ${formatMoney(units)}`;
EOF

# --- config, deploy, scripts ------------------------------------------------

f config/worker.yaml <<'EOF'
dispatch:
  batch_size: 25
  max_attempts: 5
webhooks:
  timeout_seconds: 10
  max_attempts: 8
EOF

f config/worker.production.yaml <<'EOF'
dispatch:
  batch_size: 100
  max_attempts: 9
EOF

f config/worker.staging.yaml <<'EOF'
webhooks:
  max_attempts: 3
EOF

f config/api.yaml <<'EOF'
port: 8080
log_level: info
EOF

f deploy/k8s/api.yaml <<'EOF'
apiVersion: apps/v1
kind: Deployment
metadata:
  name: api
spec:
  template:
    spec:
      containers:
        - name: api
          env:
            - name: PAYMENT_WEBHOOK_SECRET
              valueFrom: { secretKeyRef: { name: harbor, key: payment-webhook } }
EOF

f deploy/k8s/worker.yaml <<'EOF'
apiVersion: apps/v1
kind: Deployment
metadata:
  name: worker
spec:
  replicas: 4
  template:
    spec:
      containers:
        - name: worker
          env:
            - name: WORKER_ENV
              value: production
EOF

f deploy/k8s/worker-canary.yaml <<'EOF'
apiVersion: apps/v1
kind: Deployment
metadata:
  name: worker-canary
spec:
  replicas: 1
  template:
    spec:
      containers:
        - name: worker
          env:
            - name: WORKER_ENV
              value: production
            # Fail fast on the canary so bad releases surface sooner.
            - name: WORKER_DISPATCH_MAX_ATTEMPTS
              value: "2"
EOF

f scripts/send-test-webhook.sh <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

body='{"type":"failed","orderId":"demo","attempts":3}'
signature=$(printf '%s' "$body" | openssl dgst -sha256 -hmac "$PAYMENT_WEBHOOK_SECRET" | awk '{print $2}')
curl -fsS -H "x-signature: $signature" -d "$body" http://localhost:8080/webhooks/payment
EOF

f scripts/migrate.sh <<'EOF'
#!/usr/bin/env bash
set -euo pipefail

for file in db/migrations/*.sql; do
  psql "$DATABASE_URL" -v ON_ERROR_STOP=1 -f "$file"
done
EOF

export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
export GIT_AUTHOR_NAME=Dev GIT_AUTHOR_EMAIL=dev@example.com GIT_AUTHOR_DATE="2025-03-04T10:00:00+0000"
export GIT_COMMITTER_NAME=Dev GIT_COMMITTER_EMAIL=dev@example.com GIT_COMMITTER_DATE="2025-03-04T10:00:00+0000"
git init -q -b main --template=
git add -A
git commit -q -m "initial import"

echo "export FIXTURE_REPO='$repo'"
