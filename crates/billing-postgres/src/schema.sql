CREATE SCHEMA IF NOT EXISTS fp_billing_v1;
CREATE TABLE IF NOT EXISTS fp_billing_v1.resellers (
 tenant uuid NOT NULL, id uuid NOT NULL, parent uuid,
 name text NOT NULL, tier bigint NOT NULL CHECK (tier > 0),
 contact_email text NOT NULL,
 max_sites bigint NOT NULL CHECK (max_sites >= 0),
 max_databases bigint NOT NULL CHECK (max_databases >= 0),
 max_disk_gb bigint NOT NULL CHECK (max_disk_gb >= 0),
 max_bandwidth_gb bigint NOT NULL CHECK (max_bandwidth_gb >= 0),
 sites bigint NOT NULL CHECK (sites >= 0),
 databases bigint NOT NULL CHECK (databases >= 0),
 disk_gb bigint NOT NULL CHECK (disk_gb >= 0),
 bandwidth_gb bigint NOT NULL CHECK (bandwidth_gb >= 0),
 status text NOT NULL CHECK (status IN ('active','suspended')),
 created_at text NOT NULL, updated_at text NOT NULL,
 PRIMARY KEY (tenant,id),
 FOREIGN KEY (tenant,parent) REFERENCES fp_billing_v1.resellers(tenant,id)
 DEFERRABLE INITIALLY DEFERRED
);
CREATE TABLE IF NOT EXISTS fp_billing_v1.migration (
 singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
 migration_id uuid NOT NULL, digest text NOT NULL,
 state text NOT NULL CHECK (state IN ('imported','active'))
);
CREATE TABLE IF NOT EXISTS fp_billing_v1.plans (
 tenant uuid NOT NULL, id uuid NOT NULL, name text NOT NULL,
 currency text NOT NULL CHECK (currency IN ('USD','EUR','GBP')),
 grace_seconds bigint NOT NULL CHECK (grace_seconds BETWEEN 0 AND 2592000),
 rates jsonb NOT NULL, PRIMARY KEY (tenant,id)
);
CREATE TABLE IF NOT EXISTS fp_billing_v1.subscriptions (
 tenant uuid NOT NULL, reseller uuid NOT NULL, plan uuid NOT NULL,
 status text NOT NULL CHECK (status IN ('active','grace','suspended')),
 owns_suspension boolean NOT NULL DEFAULT false,
 PRIMARY KEY (tenant,reseller),
 FOREIGN KEY (tenant,reseller) REFERENCES fp_billing_v1.resellers(tenant,id),
 FOREIGN KEY (tenant,plan) REFERENCES fp_billing_v1.plans(tenant,id)
);
CREATE TABLE IF NOT EXISTS fp_billing_v1.usage (
 tenant uuid NOT NULL, reseller uuid NOT NULL, source_key text NOT NULL,
 meter text NOT NULL, quantity bigint NOT NULL CHECK (quantity >= 0),
 occurred bigint NOT NULL CHECK (occurred >= 0),
 PRIMARY KEY (tenant,reseller,source_key),
 FOREIGN KEY (tenant,reseller) REFERENCES fp_billing_v1.subscriptions(tenant,reseller)
);
CREATE INDEX IF NOT EXISTS billing_usage_period ON fp_billing_v1.usage(tenant,reseller,occurred);
CREATE TABLE IF NOT EXISTS fp_billing_v1.invoices (
 id uuid PRIMARY KEY, tenant uuid NOT NULL, reseller uuid NOT NULL,
 start_at bigint NOT NULL, end_at bigint NOT NULL CHECK (end_at > start_at),
 currency text NOT NULL, total bigint NOT NULL CHECK (total >= 0),
 lines jsonb NOT NULL, status text NOT NULL CHECK (status IN ('open','failed','paid')),
 grace_seconds bigint NOT NULL, grace_until bigint,
 UNIQUE (tenant,reseller,start_at,end_at),
 FOREIGN KEY (tenant,reseller) REFERENCES fp_billing_v1.subscriptions(tenant,reseller)
);
CREATE TABLE IF NOT EXISTS fp_billing_v1.webhooks (
 id text PRIMARY KEY, digest text NOT NULL,
 invoice uuid NOT NULL REFERENCES fp_billing_v1.invoices(id)
);
CREATE TABLE IF NOT EXISTS fp_billing_v1.audit (
 id uuid PRIMARY KEY, tenant uuid NOT NULL, reseller uuid,
 action text NOT NULL, resource text NOT NULL, actor text NOT NULL, occurred bigint NOT NULL
);
CREATE INDEX IF NOT EXISTS billing_audit_scope ON fp_billing_v1.audit(tenant,reseller,occurred);
