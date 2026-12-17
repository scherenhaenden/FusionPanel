#![forbid(unsafe_code)]
use super::{ensure_active, id, lock_tenant, BillingPostgres, Error};
use fusionpanel_control_store::{NewResellerSpec, ResellerRecord, UpdateResellerSpec};
use postgres::Row;
use uuid::Uuid;

const SELECT: &str = "SELECT r.id,r.tenant,r.parent,r.name,r.tier,r.contact_email,
 r.max_sites,r.max_databases,r.max_disk_gb,r.max_bandwidth_gb,
 r.sites,r.databases,r.disk_gb,r.bandwidth_gb,
 CASE WHEN r.status='suspended' OR s.status='suspended' THEN 'suspended' ELSE 'active' END,
 r.created_at,r.updated_at FROM fp_billing_v1.resellers r
 LEFT JOIN fp_billing_v1.subscriptions s ON s.tenant=r.tenant AND s.reseller=r.id";

fn number(row: &Row, index: usize) -> Result<u32, Error> {
    u32::try_from(row.get::<_, i64>(index)).map_err(|_| Error::Invalid)
}

fn decode(row: Row) -> Result<ResellerRecord, Error> {
    Ok(ResellerRecord {
        id: row.get(0),
        tenant_id: row.get(1),
        parent_reseller_id: row.get(2),
        name: row.get(3),
        tier: number(&row, 4)?,
        contact_email: row.get(5),
        max_sites: number(&row, 6)?,
        max_databases: number(&row, 7)?,
        disk_gb: number(&row, 8)?,
        bandwidth_gb: number(&row, 9)?,
        used_sites: number(&row, 10)?,
        used_databases: number(&row, 11)?,
        used_disk_gb: number(&row, 12)?,
        used_bandwidth_gb: number(&row, 13)?,
        status: row.get(14),
        created_at: row.get(15),
        updated_at: row.get(16),
    })
}

impl BillingPostgres {
    pub fn get_reseller(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
    ) -> Result<Option<ResellerRecord>, Error> {
        id(tenant)?;
        id(reseller)?;
        ensure_active(&mut self.client)?;
        self.client
            .query_opt(
                &format!("{SELECT} WHERE r.tenant=$1 AND r.id=$2"),
                &[&tenant, &reseller],
            )?
            .map(decode)
            .transpose()
    }

    pub fn list_resellers(&mut self, tenant: Uuid) -> Result<Vec<ResellerRecord>, Error> {
        id(tenant)?;
        ensure_active(&mut self.client)?;
        self.client
            .query(
                &format!("{SELECT} WHERE r.tenant=$1 ORDER BY r.tier,r.created_at,r.id"),
                &[&tenant],
            )?
            .into_iter()
            .map(decode)
            .collect()
    }

    pub fn create_reseller(
        &mut self,
        tenant: Uuid,
        spec: &NewResellerSpec,
        now: &str,
    ) -> Result<ResellerRecord, Error> {
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let tier: i64 = if let Some(parent) = spec.parent_reseller_id {
            id(parent)?;
            let row = tx
                .query_opt(
                    "SELECT tier FROM fp_billing_v1.resellers WHERE tenant=$1 AND id=$2",
                    &[&tenant, &parent],
                )?
                .ok_or(Error::NotFound)?;
            let parent_tier: i64 = row.get(0);
            parent_tier
                .checked_add(1)
                .filter(|n| *n <= u32::MAX as i64)
                .ok_or(Error::Invalid)?
        } else {
            1
        };
        let reseller = Uuid::new_v4();
        tx.execute(
            "INSERT INTO fp_billing_v1.resellers
             (tenant,id,parent,name,tier,contact_email,max_sites,max_databases,max_disk_gb,max_bandwidth_gb,
              sites,databases,disk_gb,bandwidth_gb,status,created_at,updated_at)
             VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,0,0,0,0,'active',$11,$11)",
            &[&tenant,&reseller,&spec.parent_reseller_id,&spec.name,&tier,&spec.contact_email,
              &(spec.max_sites as i64),&(spec.max_databases as i64),&(spec.disk_gb as i64),
              &(spec.bandwidth_gb as i64),&now],
        )?;
        let row = tx.query_one(
            &format!("{SELECT} WHERE r.tenant=$1 AND r.id=$2"),
            &[&tenant, &reseller],
        )?;
        let result = decode(row)?;
        tx.commit()?;
        Ok(result)
    }

    pub fn update_reseller(
        &mut self,
        tenant: Uuid,
        reseller: Uuid,
        spec: &UpdateResellerSpec,
        now: &str,
    ) -> Result<Option<ResellerRecord>, Error> {
        id(reseller)?;
        if !matches!(spec.status.as_str(), "active" | "suspended") {
            return Err(Error::Invalid);
        }
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let Some(row) = tx.query_opt(
            "SELECT r.sites,r.databases,r.disk_gb,r.bandwidth_gb,s.status
             FROM fp_billing_v1.resellers r LEFT JOIN fp_billing_v1.subscriptions s
             ON s.tenant=r.tenant AND s.reseller=r.id WHERE r.tenant=$1 AND r.id=$2",
            &[&tenant, &reseller],
        )?
        else {
            return Ok(None);
        };
        let billing: Option<String> = row.get(4);
        if spec.status == "active" && billing.as_deref() == Some("suspended") {
            return Err(Error::Conflict);
        }
        let sites = spec.used_sites.map(i64::from).unwrap_or_else(|| row.get(0));
        let databases = spec
            .used_databases
            .map(i64::from)
            .unwrap_or_else(|| row.get(1));
        let disk = spec
            .used_disk_gb
            .map(i64::from)
            .unwrap_or_else(|| row.get(2));
        let bandwidth = spec
            .used_bandwidth_gb
            .map(i64::from)
            .unwrap_or_else(|| row.get(3));
        tx.execute(
            "UPDATE fp_billing_v1.resellers SET name=$3,contact_email=$4,max_sites=$5,max_databases=$6,
             max_disk_gb=$7,max_bandwidth_gb=$8,sites=$9,databases=$10,disk_gb=$11,bandwidth_gb=$12,
             status=$13,updated_at=$14 WHERE tenant=$1 AND id=$2",
            &[&tenant,&reseller,&spec.name,&spec.contact_email,&(spec.max_sites as i64),
              &(spec.max_databases as i64),&(spec.disk_gb as i64),&(spec.bandwidth_gb as i64),
              &sites,&databases,&disk,&bandwidth,&spec.status,&now],
        )?;
        let result = decode(tx.query_one(
            &format!("{SELECT} WHERE r.tenant=$1 AND r.id=$2"),
            &[&tenant, &reseller],
        )?)?;
        tx.commit()?;
        Ok(Some(result))
    }

    pub fn delete_reseller(&mut self, tenant: Uuid, reseller: Uuid) -> Result<bool, Error> {
        id(reseller)?;
        let mut tx = self.client.transaction()?;
        lock_tenant(&mut tx, tenant)?;
        let protected: bool = tx
            .query_one(
                "SELECT EXISTS(SELECT 1 FROM fp_billing_v1.resellers WHERE tenant=$1 AND parent=$2)
             OR EXISTS(SELECT 1 FROM fp_billing_v1.subscriptions WHERE tenant=$1 AND reseller=$2)",
                &[&tenant, &reseller],
            )?
            .get(0);
        if protected {
            return Err(Error::Conflict);
        }
        let deleted = tx.execute(
            "DELETE FROM fp_billing_v1.resellers WHERE tenant=$1 AND id=$2",
            &[&tenant, &reseller],
        )? != 0;
        tx.commit()?;
        Ok(deleted)
    }
}
