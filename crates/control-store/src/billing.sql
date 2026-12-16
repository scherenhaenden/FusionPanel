CREATE TABLE IF NOT EXISTS billing_plans (
 tenant TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL, currency TEXT NOT NULL,
 grace_seconds INTEGER NOT NULL, rates TEXT NOT NULL, PRIMARY KEY(tenant,id)
);
CREATE TABLE IF NOT EXISTS billing_subscriptions (
 tenant TEXT NOT NULL, reseller TEXT NOT NULL, plan TEXT NOT NULL, status TEXT NOT NULL,
 owns_suspension INTEGER NOT NULL DEFAULT 0, PRIMARY KEY(tenant,reseller),
 FOREIGN KEY(tenant,plan) REFERENCES billing_plans(tenant,id)
);
CREATE TABLE IF NOT EXISTS billing_usage (
 tenant TEXT NOT NULL, reseller TEXT NOT NULL, source_key TEXT NOT NULL,
 meter TEXT NOT NULL, quantity INTEGER NOT NULL, occurred INTEGER NOT NULL,
 PRIMARY KEY(tenant,reseller,source_key)
);
CREATE INDEX IF NOT EXISTS idx_billing_usage_period ON billing_usage(tenant,reseller,occurred);
CREATE TABLE IF NOT EXISTS billing_invoices (
 id TEXT PRIMARY KEY, tenant TEXT NOT NULL, reseller TEXT NOT NULL,
 start INTEGER NOT NULL, end INTEGER NOT NULL, currency TEXT NOT NULL, total INTEGER NOT NULL,
 lines TEXT NOT NULL, status TEXT NOT NULL, grace_seconds INTEGER NOT NULL,
 grace_until INTEGER, UNIQUE(tenant,reseller,start,end)
);
CREATE TABLE IF NOT EXISTS billing_webhooks (
 id TEXT PRIMARY KEY, digest TEXT NOT NULL, invoice TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS billing_audit (
 id TEXT PRIMARY KEY, tenant TEXT NOT NULL, reseller TEXT, action TEXT NOT NULL,
 resource TEXT NOT NULL, actor TEXT NOT NULL, occurred INTEGER NOT NULL
);
CREATE TRIGGER IF NOT EXISTS billing_prevent_manual_reactivation
BEFORE UPDATE OF status ON resellers
WHEN NEW.status='active' AND EXISTS (
 SELECT 1 FROM billing_subscriptions WHERE tenant=NEW.tenant_id AND reseller=NEW.id AND status='suspended'
)
BEGIN
 SELECT RAISE(ABORT,'billing suspension must be resolved first');
END;
CREATE TRIGGER IF NOT EXISTS billing_prevent_reseller_deletion
BEFORE DELETE ON resellers
WHEN EXISTS (SELECT 1 FROM billing_subscriptions WHERE tenant=OLD.tenant_id AND reseller=OLD.id)
BEGIN
 SELECT RAISE(ABORT,'reseller has a billing subscription');
END;
