import { applyBrand } from '../branding';
import { t } from '../localization';
import React, { FormEvent, useEffect, useState } from 'react';
import { api } from '../api';
import {
  CarePlanRecord,
  IacExportResponse,
  IacPlanResponse,
  MonthlyClientReportRecord,
  OsUpdateJobRecord,
  OsUpdatePackageRecord,
  ResellerRecord,
  SshCommandAuditRecord,
  SystemdServiceRecord,
  WebSshSessionRecord,
  WhiteLabelProfile,
} from '../types/admin_ext';

export const ResellersWhiteLabelPanel: React.FC = () => {
  const [resellers, setResellers] = useState<ResellerRecord[]>([]);
  const [name, setName] = useState('');
  const [email, setEmail] = useState('');
  const [parentId, setParentId] = useState('');
  const [maxSites, setMaxSites] = useState(25);

  const [profile, setProfile] = useState<WhiteLabelProfile | null>(null);
  const [brandName, setBrandName] = useState('FusionPanel');
  const [primaryColor, setPrimaryColor] = useState('#2563eb');
  const [customDomain, setCustomDomain] = useState('');
  const [notice, setNotice] = useState<string | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const load = async () => {
    try {
      const [resList, wl] = await Promise.all([api.listResellers(), api.getWhiteLabelProfile()]);
      setResellers(resList);
      setProfile(wl);
      setBrandName(wl.brand_name);
      setPrimaryColor(wl.primary_color);
      setCustomDomain(wl.custom_domain ?? '');
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to load reseller & branding settings.');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleCreateReseller = async (e: FormEvent) => {
    e.preventDefault();
    if (!name.trim() || !email.trim()) return;
    setErr(null);
    setNotice(null);
    try {
      await api.createReseller({
        name: name.trim(),
        contact_email: email.trim(),
        parent_reseller_id: parentId || null,
        max_sites: maxSites,
        max_databases: maxSites,
        disk_gb: 100,
        bandwidth_gb: 1000,
      });
      setName('');
      setEmail('');
      setParentId('');
      setNotice('Reseller account created.');
      await load();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to create reseller.');
    }
  };

  const handleDeleteReseller = async (id: string) => {
    setErr(null);
    try {
      await api.deleteReseller(id);
      await load();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to delete reseller.');
    }
  };

  const handleSaveWhiteLabel = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    setNotice(null);
    try {
      const updated = await api.updateWhiteLabelProfile({
        brand_name: brandName.trim(),
        primary_color: primaryColor.trim(),
        custom_domain: customDomain.trim() || null,
      });
      setProfile(updated);
      applyBrand(updated);
      setNotice('White-label branding saved.');
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to update white-label branding.');
    }
  };

  return (
    <div className="space-y-6">
      {err && <div className="text-sm text-red-600 dark:text-red-400">{err}</div>}
      {notice && <div className="text-sm text-emerald-600 dark:text-emerald-400">{notice}</div>}

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-4">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Reseller Hierarchy</h2>
        <form onSubmit={handleCreateReseller} className="grid grid-cols-1 md:grid-cols-5 gap-2">
          <input
            type="text"
            placeholder="Reseller Name"
            value={name}
            onChange={(e) => setName(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <input
            type="email"
            placeholder="Contact Email"
            value={email}
            onChange={(e) => setEmail(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <select
            value={parentId}
            onChange={(e) => setParentId(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            <option value="">Root Tier (Tier 1)</option>
            {resellers.map((r) => (
              <option key={r.id} value={r.id}>
                Child of {r.name} (Tier {r.tier})
              </option>
            ))}
          </select>
          <input
            type="number"
            min={1}
            value={maxSites}
            onChange={(e) => setMaxSites(Number(e.target.value) || 1)}
            aria-label="Max Sites"
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded brand-button text-white "
          >
            Add Reseller
          </button>
        </form>

        <div className="space-y-2">
          {resellers.map((r) => (
            <div
              key={r.id}
              className="flex items-center justify-between p-2.5 rounded border border-gray-200 dark:border-gray-700 text-sm"
            >
              <div>
                <span className="font-medium text-gray-900 dark:text-white">{r.name}</span>{' '}
                <span className="text-xs text-gray-500 dark:text-gray-400">
                  (Tier {r.tier} · {r.contact_email} · Sites {r.used_sites}/{r.max_sites})
                </span>
              </div>
              <button
                type="button"
                onClick={() => void handleDeleteReseller(r.id)}
                className="px-2.5 py-1 text-xs rounded border border-red-300 text-red-600 hover:bg-red-50 dark:border-red-800 dark:text-red-400"
              >{t("Delete")}</button>
            </div>
          ))}
        </div>
      </section>

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">White-Label Branding</h2>
        {profile && (
          <div className="text-xs text-gray-500 dark:text-gray-400">
            Active Brand: {profile.brand_name} ({profile.primary_color})
          </div>
        )}
        <form onSubmit={handleSaveWhiteLabel} className="grid grid-cols-1 md:grid-cols-4 gap-2">
          <input
            type="text"
            placeholder="Brand Name"
            value={brandName}
            onChange={(e) => setBrandName(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <input
            type="text"
            placeholder="#2563eb"
            value={primaryColor}
            onChange={(e) => setPrimaryColor(e.target.value)}
            className="px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <input
            type="text"
            placeholder="Custom Domain (optional)"
            value={customDomain}
            onChange={(e) => setCustomDomain(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded brand-button text-white "
          >
            Save Branding
          </button>
        </form>
      </section>
    </div>
  );
};

export const WebSshSystemdPanel: React.FC = () => {
  const [sessions, setSessions] = useState<WebSshSessionRecord[]>([]);
  const [selectedSessionId, setSelectedSessionId] = useState('');
  const [targetHost, setTargetHost] = useState('node-1.internal');
  const [targetUser, setTargetUser] = useState('deploy');
  const [command, setCommand] = useState('uptime');
  const [output, setOutput] = useState('');
  const [audit, setAudit] = useState<SshCommandAuditRecord[]>([]);

  const [services, setServices] = useState<SystemdServiceRecord[]>([]);
  const [packages, setPackages] = useState<OsUpdatePackageRecord[]>([]);
  const [jobs, setJobs] = useState<OsUpdateJobRecord[]>([]);
  const [err, setErr] = useState<string | null>(null);

  const load = async () => {
    try {
      const [sessList, svcData, osData] = await Promise.all([
        api.listSshSessions(),
        api.listSystemdServices(),
        api.listOsUpdates(),
      ]);
      setSessions(sessList);
      if (!selectedSessionId && sessList.length > 0) {
        setSelectedSessionId(sessList[0].id);
      }
      setServices(svcData.services);
      setPackages(osData.packages);
      setJobs(osData.jobs);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to load host operations.');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleOpenSession = async (e: FormEvent) => {
    e.preventDefault();
    setErr(null);
    try {
      const s = await api.createSshSession({ target_host: targetHost, target_user: targetUser });
      setSelectedSessionId(s.id);
      await load();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to open SSH session.');
    }
  };

  const handleExec = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedSessionId) return;
    setErr(null);
    try {
      const res = await api.execSshCommand(selectedSessionId, command);
      setOutput(res.output);
      setAudit(await api.listSshAudit(selectedSessionId));
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Command blocked.');
    }
  };

  const handleServiceAction = async (unit: string, action: 'start' | 'stop' | 'restart' | 'reload') => {
    setErr(null);
    try {
      await api.runSystemdAction(unit, action);
      const svcData = await api.listSystemdServices();
      setServices(svcData.services);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Service action failed.');
    }
  };

  const handleOsUpdate = async (mode: 'dry_run' | 'apply') => {
    setErr(null);
    try {
      const res = await api.runOsUpdates(mode, true);
      setPackages(res.packages);
      setJobs((prev) => [res.job, ...prev]);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'OS update run failed.');
    }
  };

  return (
    <div className="space-y-6">
      {err && <div className="text-sm text-red-600 dark:text-red-400">{err}</div>}

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Restricted Web SSH Terminal</h2>
        <form onSubmit={handleOpenSession} className="flex flex-wrap gap-2">
          <input
            type="text"
            value={targetHost}
            onChange={(e) => setTargetHost(e.target.value)}
            placeholder="Target Host"
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <input
            type="text"
            value={targetUser}
            onChange={(e) => setTargetUser(e.target.value)}
            placeholder="Jailed User"
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded brand-button text-white "
          >
            Open SSH Session
          </button>
        </form>

        {sessions.length > 0 && (
          <form onSubmit={handleExec} className="flex gap-2">
            <select
              value={selectedSessionId}
              onChange={(e) => setSelectedSessionId(e.target.value)}
              className="px-2.5 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            >
              {sessions.map((s) => (
                <option key={s.id} value={s.id}>
                  {s.target_user}@{s.target_host} ({s.status})
                </option>
              ))}
            </select>
            <input
              type="text"
              value={command}
              onChange={(e) => setCommand(e.target.value)}
              placeholder="uptime"
              className="flex-1 px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
            />
            <button
              type="submit"
              className="px-3 py-1.5 text-sm font-medium rounded bg-emerald-600 text-white hover:bg-emerald-700"
            >
              Run Jailed
            </button>
          </form>
        )}

        {output && (
          <pre className="p-2.5 rounded bg-gray-50 dark:bg-gray-900 text-xs font-mono text-gray-800 dark:text-gray-200">
            {output}
          </pre>
        )}
        {audit.length > 0 && (
          <div className="text-xs text-gray-500 dark:text-gray-400">
            Audited commands: {audit.length}
          </div>
        )}
      </section>

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Systemd Services</h2>
        <div className="space-y-2">
          {services.map((svc) => (
            <div
              key={svc.unit}
              className="flex flex-wrap items-center justify-between gap-2 p-2.5 rounded border border-gray-200 dark:border-gray-700 text-sm"
            >
              <div>
                <span className="font-mono font-medium text-gray-900 dark:text-white">{svc.unit}</span>{' '}
                <span className="text-xs text-gray-500 dark:text-gray-400">
                  ({svc.active_state}/{svc.sub_state})
                </span>
              </div>
              <div className="flex gap-1.5">
                {(['restart', 'reload', 'stop'] as const).map((act) => (
                  <button
                    key={act}
                    type="button"
                    onClick={() => void handleServiceAction(svc.unit, act)}
                    className="px-2 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 hover:bg-gray-100 dark:hover:bg-gray-700 dark:text-white"
                  >
                    {act}
                  </button>
                ))}
              </div>
            </div>
          ))}
        </div>
      </section>

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">OS Updates</h2>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => void handleOsUpdate('dry_run')}
              className="px-3 py-1.5 text-xs rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
            >
              Pre-Check (Dry Run)
            </button>
            <button
              type="button"
              onClick={() => void handleOsUpdate('apply')}
              className="px-3 py-1.5 text-xs rounded bg-blue-600 text-white hover:bg-blue-700"
            >
              Apply Security Updates
            </button>
          </div>
        </div>
        <div className="text-xs text-gray-600 dark:text-gray-300">
          Pending packages: {packages.filter((p) => p.status === 'pending').length} · Jobs run: {jobs.length}
        </div>
      </section>
    </div>
  );
};

export const IacCareReportsPanel: React.FC = () => {
  const [iacExport, setIacExport] = useState<IacExportResponse | null>(null);
  const [iacPlan, setIacPlan] = useState<IacPlanResponse | null>(null);
  const [carePlans, setCarePlans] = useState<CarePlanRecord[]>([]);
  const [reports, setReports] = useState<MonthlyClientReportRecord[]>([]);

  const [cpName, setCpName] = useState('');
  const [cpClient, setCpClient] = useState('');
  const [repClient, setRepClient] = useState('');
  const [repMonth, setRepMonth] = useState('2026-12');
  const [err, setErr] = useState<string | null>(null);

  const load = async () => {
    try {
      const [cpList, repList] = await Promise.all([api.listCarePlans(), api.listMonthlyReports()]);
      setCarePlans(cpList);
      setReports(repList);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to load care plans and reports.');
    }
  };

  useEffect(() => {
    void load();
  }, []);

  const handleExportIac = async () => {
    setErr(null);
    try {
      const res = await api.exportIac('hcl');
      setIacExport(res);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to export IaC.');
    }
  };

  const handlePlanIac = async () => {
    if (!iacExport) return;
    setErr(null);
    try {
      setIacPlan(await api.planIac('hcl', iacExport.hcl));
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'IaC plan failed.');
    }
  };

  const handleCreateCarePlan = async (e: FormEvent) => {
    e.preventDefault();
    if (!cpName.trim() || !cpClient.trim()) return;
    setErr(null);
    try {
      await api.createCarePlan({
        name: cpName.trim(),
        tier: 'growth',
        sla_uptime_pct: 99.95,
        backup_frequency: 'daily',
        security_scan_cadence: 'weekly',
        monthly_hours: 4,
        client_name: cpClient.trim(),
      });
      setCpName('');
      setCpClient('');
      await load();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to create care plan.');
    }
  };

  const handleGenerateReport = async (e: FormEvent) => {
    e.preventDefault();
    if (!repClient.trim()) return;
    setErr(null);
    try {
      await api.generateMonthlyReport({
        client_name: repClient.trim(),
        period_month: repMonth.trim(),
        care_plan_id: carePlans[0]?.id ?? null,
      });
      setRepClient('');
      await load();
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to generate report.');
    }
  };

  return (
    <div className="space-y-6">
      {err && <div className="text-sm text-red-600 dark:text-red-400">{err}</div>}

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
            Infrastructure as Code (Terraform / HCL)
          </h2>
          <div className="flex gap-2">
            <button
              type="button"
              onClick={() => void handleExportIac()}
              className="px-3 py-1.5 text-sm rounded bg-blue-600 text-white hover:bg-blue-700"
            >
              Export HCL
            </button>
            {iacExport && (
              <button
                type="button"
                onClick={() => void handlePlanIac()}
                className="px-3 py-1.5 text-sm rounded bg-emerald-600 text-white hover:bg-emerald-700"
              >
                Dry-Run Plan
              </button>
            )}
          </div>
        </div>
        {iacPlan && <div className="text-xs text-emerald-600 dark:text-emerald-400">{iacPlan.summary}</div>}
        {iacExport && (
          <pre className="p-2.5 rounded bg-gray-50 dark:bg-gray-900 text-xs font-mono overflow-x-auto text-gray-800 dark:text-gray-200">
            {iacExport.hcl}
          </pre>
        )}
      </section>

      <section className="p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Care Plans & Client Reports</h2>
        <form onSubmit={handleCreateCarePlan} className="grid grid-cols-1 md:grid-cols-3 gap-2">
          <input
            type="text"
            placeholder="Care Plan Name"
            value={cpName}
            onChange={(e) => setCpName(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <input
            type="text"
            placeholder="Client Name"
            value={cpClient}
            onChange={(e) => setCpClient(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded brand-button text-white "
          >
            Create Care Plan
          </button>
        </form>

        <form onSubmit={handleGenerateReport} className="grid grid-cols-1 md:grid-cols-3 gap-2">
          <input
            type="text"
            placeholder="Report Client Name"
            value={repClient}
            onChange={(e) => setRepClient(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <input
            type="text"
            placeholder="2026-12"
            value={repMonth}
            onChange={(e) => setRepMonth(e.target.value)}
            className="px-3 py-1.5 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          />
          <button
            type="submit"
            className="px-3 py-1.5 text-sm font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
          >
            Generate Monthly Report
          </button>
        </form>

        <div className="space-y-1.5 text-xs text-gray-600 dark:text-gray-300">
          <div>Active Care Plans: {carePlans.length}</div>
          {reports.map((rep) => (
            <div key={rep.id} className="p-2 rounded border border-gray-200 dark:border-gray-700">
              <span className="font-semibold">{rep.client_name}</span> ({rep.period_month}) — {rep.summary}
            </div>
          ))}
        </div>
      </section>
    </div>
  );
};
