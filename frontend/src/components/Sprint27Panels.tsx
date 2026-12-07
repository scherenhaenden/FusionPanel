import React, { FormEvent, useEffect, useState } from 'react';
import { api, DatabaseRecord, DnsZoneRecord } from '../api';
import { MailDomainRecord } from '../types';
import {
  DatabaseSchemaResponse,
  DnssecKeyRecord,
  DnsZoneTemplate,
  MailDeliveryLog,
  MailSecurityPolicy,
} from '../types/net_db_ext';

export const DatabaseExplorerPanel: React.FC<{ databases: DatabaseRecord[] }> = ({ databases }) => {
  const [selectedDbId, setSelectedDbId] = useState('');
  const [schema, setSchema] = useState<DatabaseSchemaResponse | null>(null);
  const [query, setQuery] = useState('SELECT 1');
  const [rows, setRows] = useState<Array<Record<string, unknown>>>([]);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    if (!selectedDbId && databases.length > 0) {
      setSelectedDbId(databases[0].id);
    }
  }, [databases, selectedDbId]);

  if (databases.length === 0) return null;

  const handleLoadSchema = async () => {
    if (!selectedDbId) return;
    setErr(null);
    try {
      setSchema(await api.getDatabaseSchema(selectedDbId));
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Failed to load schema.');
    }
  };

  const handleRunQuery = async (e: FormEvent) => {
    e.preventDefault();
    if (!selectedDbId) return;
    setErr(null);
    try {
      const res = await api.runReadonlyDatabaseQuery(selectedDbId, query);
      setRows(res.rows);
    } catch (e) {
      setErr(e instanceof Error ? e.message : 'Query rejected.');
    }
  };

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Read-Only SQL & Schema Explorer</h2>
        <div className="flex items-center gap-2">
          <select
            value={selectedDbId}
            onChange={(e) => setSelectedDbId(e.target.value)}
            className="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
          >
            {databases.map((db) => (
              <option key={db.id} value={db.id}>
                {db.name} ({db.engine})
              </option>
            ))}
          </select>
          <button
            type="button"
            onClick={() => void handleLoadSchema()}
            className="px-3 py-1 text-sm rounded bg-gray-100 hover:bg-gray-200 dark:bg-gray-700 dark:text-white"
          >
            Inspect Schema
          </button>
        </div>
      </div>

      {err && <div className="text-xs text-red-600 dark:text-red-400">{err}</div>}

      {schema && (
        <div className="text-xs text-gray-600 dark:text-gray-300">
          Tables ({schema.tables.length}): {schema.tables.map((t) => t.table_name).join(', ')}
        </div>
      )}

      <form onSubmit={handleRunQuery} className="flex gap-2">
        <input
          type="text"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder="SELECT 1"
          className="flex-1 px-3 py-1.5 text-sm font-mono rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="submit"
          className="px-3 py-1.5 text-sm font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Run Read-Only
        </button>
      </form>

      {rows.length > 0 && (
        <pre className="p-2 rounded bg-gray-50 dark:bg-gray-900 text-xs overflow-x-auto text-gray-800 dark:text-gray-200">
          {JSON.stringify(rows, null, 2)}
        </pre>
      )}
    </section>
  );
};

export const DnssecTemplatesPanel: React.FC<{ zones: DnsZoneRecord[] }> = ({ zones }) => {
  const [selectedZoneId, setSelectedZoneId] = useState('');
  const [keys, setKeys] = useState<DnssecKeyRecord[]>([]);
  const [templates, setTemplates] = useState<DnsZoneTemplate[]>([]);
  const [tplName, setTplName] = useState('');
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    if (!selectedZoneId && zones.length > 0) {
      setSelectedZoneId(zones[0].id);
    }
    api.listDnsTemplates().then(setTemplates).catch(() => setTemplates([]));
  }, [zones, selectedZoneId]);

  useEffect(() => {
    if (!selectedZoneId) return;
    api.listDnssecKeys(selectedZoneId).then(setKeys).catch(() => setKeys([]));
  }, [selectedZoneId]);

  if (zones.length === 0) return null;

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">DNSSEC & Zone Templates</h2>
        <select
          value={selectedZoneId}
          onChange={(e) => setSelectedZoneId(e.target.value)}
          className="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          {zones.map((z) => (
            <option key={z.id} value={z.id}>
              {z.domain}
            </option>
          ))}
        </select>
      </div>

      {notice && <div className="text-xs text-green-600 dark:text-green-400">{notice}</div>}

      <div className="flex flex-wrap gap-2">
        <button
          type="button"
          onClick={() =>
            void api.signDnsZone(selectedZoneId).then((k) => {
              setKeys((prev) => [k, ...prev]);
              setNotice(`Zone signed (tag ${k.key_tag}).`);
            })
          }
          className="px-3 py-1.5 text-xs font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Sign Zone (DNSSEC)
        </button>
        <button
          type="button"
          onClick={() =>
            void api.rolloverDnssecKey(selectedZoneId).then((k) => {
              setKeys((prev) => [k, ...prev]);
              setNotice(`DNSSEC key rolled over (new tag ${k.key_tag}).`);
            })
          }
          className="px-3 py-1.5 text-xs font-medium rounded bg-indigo-600 text-white hover:bg-indigo-700"
        >
          Rollover Key
        </button>
      </div>

      {keys.length > 0 && (
        <div className="text-xs space-y-1">
          {keys.slice(0, 3).map((k) => (
            <div key={k.id} className="font-mono text-gray-700 dark:text-gray-300">
              [{k.state}] {k.algorithm} tag={k.key_tag}
            </div>
          ))}
        </div>
      )}

      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const tpl = await api.createDnsTemplate({
            name: tplName.trim(),
            records: [{ record_type: 'A', name: '@', value: '203.0.113.10', ttl: 300 }],
          });
          setTemplates((prev) => [tpl, ...prev]);
          setTplName('');
          setNotice(`Template ${tpl.name} saved.`);
        }}
        className="flex gap-2 pt-2 border-t dark:border-gray-700"
      >
        <input
          type="text"
          required
          value={tplName}
          onChange={(e) => setTplName(e.target.value)}
          placeholder="New template name"
          className="px-2.5 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="submit"
          className="px-3 py-1 text-xs font-medium rounded bg-gray-700 text-white hover:bg-gray-600"
        >
          Save Template
        </button>
      </form>

      {templates.length > 0 && (
        <div className="flex flex-wrap gap-2 text-xs">
          {templates.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() =>
                void api
                  .applyDnsTemplate(selectedZoneId, t.id)
                  .then((r) => setNotice(`Applied ${t.name} (${r.records_count} records).`))
              }
              className="px-2 py-1 rounded border border-gray-300 dark:border-gray-600 text-gray-800 dark:text-gray-200 hover:bg-gray-100 dark:hover:bg-gray-700"
            >
              Apply: {t.name}
            </button>
          ))}
        </div>
      )}
    </section>
  );
};

export const MailPolicyLogsPanel: React.FC<{ domains: MailDomainRecord[] }> = ({ domains }) => {
  const [selectedDomainId, setSelectedDomainId] = useState('');
  const [policy, setPolicy] = useState<MailSecurityPolicy | null>(null);
  const [logs, setLogs] = useState<MailDeliveryLog[]>([]);
  const [rspamd, setRspamd] = useState(true);
  const [relayHost, setRelayHost] = useState('');
  const [webmailUrl, setWebmailUrl] = useState('');
  const [notice, setNotice] = useState<string | null>(null);

  useEffect(() => {
    if (!selectedDomainId && domains.length > 0) {
      setSelectedDomainId(domains[0].id);
    }
  }, [domains, selectedDomainId]);

  useEffect(() => {
    if (!selectedDomainId) return;
    api
      .getMailPolicy(selectedDomainId)
      .then((p) => {
        setPolicy(p);
        if (p) {
          setRspamd(p.rspamd_enabled);
          setRelayHost(p.relay_host ?? '');
          setWebmailUrl(p.webmail_url ?? '');
        }
      })
      .catch(() => setPolicy(null));
    api.listMailLogs(selectedDomainId).then(setLogs).catch(() => setLogs([]));
  }, [selectedDomainId]);

  if (domains.length === 0) return null;

  return (
    <section className="mt-6 p-4 rounded-lg bg-white dark:bg-gray-800 border border-gray-200 dark:border-gray-700 space-y-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold text-gray-900 dark:text-white">
          Antispam (Rspamd), SMTP Relay, Webmail & Logs
        </h2>
        <select
          value={selectedDomainId}
          onChange={(e) => setSelectedDomainId(e.target.value)}
          className="px-2.5 py-1 text-sm rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        >
          {domains.map((d) => (
            <option key={d.id} value={d.id}>
              {d.domain}
            </option>
          ))}
        </select>
      </div>

      {notice && <div className="text-xs text-green-600 dark:text-green-400">{notice}</div>}

      <form
        onSubmit={async (e) => {
          e.preventDefault();
          const updated = await api.updateMailPolicy(selectedDomainId, {
            rspamd_enabled: rspamd,
            spam_reject_score: policy?.spam_reject_score ?? 15,
            greylist_enabled: policy?.greylist_enabled ?? true,
            relay_host: relayHost.trim() || undefined,
            webmail_url: webmailUrl.trim() || undefined,
          });
          setPolicy(updated);
          setNotice('Mail security & relay policy saved.');
        }}
        className="grid grid-cols-1 sm:grid-cols-4 gap-2 items-center"
      >
        <label className="inline-flex items-center gap-2 text-xs text-gray-700 dark:text-gray-300">
          <input type="checkbox" checked={rspamd} onChange={(e) => setRspamd(e.target.checked)} />
          Rspamd Antispam
        </label>
        <input
          type="text"
          value={relayHost}
          onChange={(e) => setRelayHost(e.target.value)}
          placeholder="SMTP Relay Host"
          className="px-2.5 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <input
          type="url"
          value={webmailUrl}
          onChange={(e) => setWebmailUrl(e.target.value)}
          placeholder="https://webmail.example.com"
          className="px-2.5 py-1 text-xs rounded border border-gray-300 dark:border-gray-600 dark:bg-gray-900 dark:text-white"
        />
        <button
          type="submit"
          className="px-3 py-1 text-xs font-medium rounded bg-blue-600 text-white hover:bg-blue-700"
        >
          Save Mail Policy
        </button>
      </form>

      <div className="text-xs text-gray-500 dark:text-gray-400">
        {logs.length === 0 ? 'No mail delivery logs recorded.' : `${logs.length} delivery log entries.`}
      </div>
    </section>
  );
};
