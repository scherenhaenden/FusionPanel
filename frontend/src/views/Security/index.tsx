import { t } from '../../localization';
import React, { useState, useEffect } from 'react';
import {
  api,
  SecretRotationRecord,
  SecurityPolicyRevisionRecord,
} from '../../api';
import { TenantIsolationPanel } from '../../components/Sprint32Panels';
import { SecurityCompliancePanel } from '../../components/Sprint36Panels';

interface SecurityRule {
  id?: number | string;
  port: string;
  protocol: string;
  sourceCidr: string;
  action: string;
  priority: number;
}

export default function SecurityRulesUI() {
  const [rules, setRules] = useState<SecurityRule[]>([]);
  const [isModalOpen, setIsModalOpen] = useState(false);
  const [showSshWarning, setShowSshWarning] = useState(false);
  const [isLoading, setIsLoading] = useState(true);
  const [apiError, setApiError] = useState<string | null>(null);
  const [mfaEnabled, setMfaEnabled] = useState(false);
  const [mfaSecret, setMfaSecret] = useState<string | null>(null);
  const [mfaUri, setMfaUri] = useState<string | null>(null);
  const [mfaCode, setMfaCode] = useState('');
  const [mfaStatusMsg, setMfaStatusMsg] = useState<string | null>(null);
  const [policyRevisions, setPolicyRevisions] = useState<SecurityPolicyRevisionRecord[]>([]);
  const [rotations, setRotations] = useState<SecretRotationRecord[]>([]);
  const [rotNodeId, setRotNodeId] = useState('');
  const [rotScope, setRotScope] = useState('service_token');
  const [rotTarget, setRotTarget] = useState('');
  const [rotSecret, setRotSecret] = useState('');

  const loadRules = async () => {
    setIsLoading(true);
    setApiError(null);
    try {
      const [data, mfa, policies, rots] = await Promise.all([
        api.getSecurityRules(),
        api.getMfaStatus(),
        api.listSecurityPolicies().catch(() => [] as SecurityPolicyRevisionRecord[]),
        api.listSecretRotations().catch(() => [] as SecretRotationRecord[]),
      ]);
      setRules(data || []);
      setMfaEnabled(Boolean(mfa?.enabled));
      setPolicyRevisions(policies || []);
      setRotations(rots || []);
    } catch (e: any) {
      setApiError(e?.response?.data?.error?.message || e.message || 'Failed to load security rules');
    } finally {
      setIsLoading(false);
    }
  };

  const handleRotateSecret = async (e: React.FormEvent) => {
    e.preventDefault();
    setApiError(null);
    const submittedSecret = rotSecret;
    setRotSecret('');
    try {
      await api.rotateScopedSecret({
        node_id: rotNodeId.trim(),
        secret_scope: rotScope,
        target_name: rotTarget.trim(),
        new_secret: submittedSecret,
      });
      setRotTarget('');
      await loadRules();
    } catch (err: any) {
      setApiError(err?.response?.data?.error?.message || err.message || 'Secret rotation failed');
    }
  };

  const handleEnrollMfa = async () => {
    setApiError(null);
    setMfaStatusMsg(null);
    try {
      const res = await api.enrollMfa();
      setMfaSecret(res.secret);
      setMfaUri(res.otpauth_url);
    } catch (e: any) {
      setApiError(e?.response?.data?.error?.message || e.message || 'Failed to enroll MFA');
    }
  };

  const handleVerifyMfa = async (e: React.FormEvent) => {
    e.preventDefault();
    setApiError(null);
    try {
      const res = await api.verifyMfa(mfaCode.trim());
      setMfaEnabled(res.enabled);
      setMfaSecret(null);
      setMfaUri(null);
      setMfaCode('');
      setMfaStatusMsg('Two-factor authentication is now enabled.');
    } catch (e: any) {
      setApiError(e?.response?.data?.error?.message || e.message || 'Invalid TOTP code');
    }
  };

  const handleDisableMfa = async () => {
    setApiError(null);
    try {
      await api.disableMfa();
      setMfaEnabled(false);
      setMfaStatusMsg('Two-factor authentication disabled.');
    } catch (e: any) {
      setApiError(e?.response?.data?.error?.message || e.message || 'Failed to disable MFA');
    }
  };

  useEffect(() => {
    loadRules();
  }, []);

  // Form State
  const [port, setPort] = useState('');
  const [protocol, setProtocol] = useState('TCP');
  const [sourceCidr, setSourceCidr] = useState('');
  const [action, setAction] = useState('Allow');
  const [priority, setPriority] = useState('');

  const [error, setError] = useState('');

  const validatePort = (portValue: string) => {
    const portRegex = /^(\d+)(?:-(\d+))?$/;
    const match = portValue.match(portRegex);

    if (!match) return false;

    const p1 = parseInt(match[1], 10);
    const p2 = match[2] ? parseInt(match[2], 10) : p1;

    if (p1 < 1 || p1 > 65535 || p2 < 1 || p2 > 65535) return false;
    if (match[2] && p1 >= p2) return false;

    return true;
  };

  const handlePortChange = (e: React.ChangeEvent<HTMLInputElement>) => {
    const val = e.target.value;
    setPort(val);
    if (val === '22' || val.startsWith('22-') || val.endsWith('-22') || val.includes('-22-') || val === '22') {
      setShowSshWarning(true);
    } else {
      // Check range specifically for 22 if valid range
      const match = val.match(/^(\d+)(?:-(\d+))?$/);
      if (match) {
        const p1 = parseInt(match[1], 10);
        const p2 = match[2] ? parseInt(match[2], 10) : p1;
        if (p1 <= 22 && p2 >= 22) {
          setShowSshWarning(true);
        } else {
          setShowSshWarning(false);
        }
      } else {
        setShowSshWarning(false);
      }
    }
  };

  const handleAddRule = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!validatePort(port)) {
      setError('Invalid port or port range. Must be 1-65535 or a valid range (e.g., 8000-8080).');
      return;
    }

    setError('');
    setApiError(null);
    const newRule = {
      port,
      protocol,
      sourceCidr: sourceCidr || '0.0.0.0/0',
      action,
      priority: parseInt(priority, 10) || 100
    };

    try {
      const createdRule = await api.addSecurityRule(newRule);
      setRules([...rules, createdRule]);
      setIsModalOpen(false);

      // Reset form
      setPort('');
      setProtocol('TCP');
      setSourceCidr('');
      setAction('Allow');
      setPriority('');
      setShowSshWarning(false);
    } catch (e: any) {
      setApiError(e?.response?.data?.error?.message || e.message || 'Failed to add security rule');
    }
  };

  return (
    <div style={{ padding: '20px', fontFamily: 'sans-serif' }}>
      <h1>Security & Firewall Rules</h1>

      {apiError && <div role="alert" className="error-banner text-red-500 mb-4">{apiError} <button onClick={loadRules} className="underline ml-2">{t("Retry")}</button></div>}

      <div className="mb-6 rounded-lg border border-gray-200 bg-white p-4 dark:border-gray-700 dark:bg-gray-800">
        <div className="flex items-center justify-between">
          <div>
            <h2 className="text-lg font-semibold text-gray-900 dark:text-white">Two-Factor Authentication (TOTP MFA)</h2>
            <p className="text-sm text-gray-500 dark:text-gray-400">
              Status: <strong>{mfaEnabled ? 'Enabled' : 'Disabled'}</strong>
            </p>
          </div>
          {!mfaEnabled ? (
            <button
              type="button"
              onClick={handleEnrollMfa}
              className="rounded-lg brand-button px-3 py-1.5 text-sm font-medium text-white "
            >
              Enable MFA
            </button>
          ) : (
            <button
              type="button"
              onClick={handleDisableMfa}
              className="rounded-lg border border-red-300 px-3 py-1.5 text-sm font-medium text-red-600 hover:bg-red-50"
            >
              Disable MFA
            </button>
          )}
        </div>
        {mfaStatusMsg && (
          <p role="status" className="mt-2 text-sm text-emerald-700 dark:text-emerald-300">
            {mfaStatusMsg}
          </p>
        )}
        {mfaSecret && (
          <form onSubmit={handleVerifyMfa} className="mt-4 space-y-3 border-t border-gray-200 pt-4 dark:border-gray-700">
            <p className="text-sm text-gray-700 dark:text-gray-300">
              Add this TOTP secret to your authenticator app: <code className="font-mono font-semibold">{mfaSecret}</code>
            </p>
            {mfaUri && (
              <p className="break-all text-xs font-mono text-gray-500 dark:text-gray-400">{mfaUri}</p>
            )}
            <div className="flex items-center gap-2">
              <input
                type="text"
                aria-label="TOTP Code"
                value={mfaCode}
                onChange={(e) => setMfaCode(e.target.value)}
                placeholder="6-digit code"
                maxLength={6}
                required
                className="rounded border border-gray-300 px-3 py-1.5 font-mono text-sm dark:border-gray-600 dark:bg-gray-900 dark:text-white"
              />
              <button
                type="submit"
                className="rounded bg-emerald-600 px-3 py-1.5 text-sm font-medium text-white hover:bg-emerald-700"
              >
                Verify & Enable
              </button>
            </div>
          </form>
        )}
      </div>

      {showSshWarning && (
        <div style={{ backgroundColor: '#ffcccc', color: '#cc0000', padding: '10px', marginBottom: '20px', borderRadius: '4px', border: '1px solid #cc0000' }}>
          <strong>Warning! Emergency SSH Lockout Risk:</strong> You are modifying a rule for port 22. Ensure you do not lock yourself out.
        </div>
      )}

      <button onClick={() => setIsModalOpen(true)} style={{ marginBottom: '15px', padding: '8px 16px', cursor: 'pointer' }}>
        Add Rule
      </button>

      {isModalOpen && (
        <div style={{ position: 'fixed', top: 0, left: 0, right: 0, bottom: 0, backgroundColor: 'rgba(0,0,0,0.5)', display: 'flex', alignItems: 'center', justifyContent: 'center' }}>
          <div style={{ backgroundColor: 'white', padding: '20px', borderRadius: '5px', width: '400px' }}>
            <h2>Add Firewall Rule</h2>
            {error && <p style={{ color: 'red' }}>{error}</p>}
            <form onSubmit={handleAddRule} style={{ display: 'flex', flexDirection: 'column', gap: '10px' }}>

              <label>
                Port (e.g., 80, 8000-8080):
                <input type="text" value={port} onChange={handlePortChange} required style={{ width: '100%', marginTop: '5px' }} />
              </label>

              <label>
                Protocol:
                <select value={protocol} onChange={e => setProtocol(e.target.value)} style={{ width: '100%', marginTop: '5px' }}>
                  <option value="TCP">TCP</option>
                  <option value="UDP">UDP</option>
                  <option value="ICMP">ICMP</option>
                  <option value="ALL">ALL</option>
                </select>
              </label>

              <label>
                Source CIDR:
                <input type="text" value={sourceCidr} onChange={e => setSourceCidr(e.target.value)} placeholder="0.0.0.0/0" style={{ width: '100%', marginTop: '5px' }} />
              </label>

              <label>
                Action:
                <select value={action} onChange={e => setAction(e.target.value)} style={{ width: '100%', marginTop: '5px' }}>
                  <option value="Allow">Allow</option>
                  <option value="Deny">Deny</option>
                </select>
              </label>

              <label>
                Priority:
                <input type="number" value={priority} onChange={e => setPriority(e.target.value)} placeholder="100" style={{ width: '100%', marginTop: '5px' }} />
              </label>

              <div style={{ display: 'flex', gap: '10px', marginTop: '10px' }}>
                <button type="submit" style={{ flex: 1, padding: '8px' }}>Save Rule</button>
                <button type="button" onClick={() => { setIsModalOpen(false); setShowSshWarning(false); setError(''); }} style={{ flex: 1, padding: '8px' }}>{t("Cancel")}</button>
              </div>
            </form>
          </div>
        </div>
      )}

      {isLoading ? (
        <div>{t("Loading...")}</div>
      ) : (
        <table style={{ width: '100%', borderCollapse: 'collapse', textAlign: 'left' }}>
          <thead>
            <tr style={{ borderBottom: '2px solid #ddd' }}>
              <th style={{ padding: '10px' }}>{t("Port")}</th>
              <th>Protocol</th>
              <th>Source CIDR</th>
              <th>{t("Action")}</th>
              <th>Priority</th>
            </tr>
          </thead>
          <tbody>
            {rules.map(rule => (
              <tr key={rule.id || Math.random()} style={{ borderBottom: '1px solid #eee' }}>
                <td style={{ padding: '10px' }}>{rule.port}</td>
                <td>{rule.protocol}</td>
                <td>{rule.sourceCidr}</td>
                <td>{rule.action}</td>
                <td>{rule.priority}</td>
              </tr>
            ))}
            {rules.length === 0 && (
              <tr>
                <td colSpan={5} style={{ padding: '10px', textAlign: 'center' }}>No security rules found.</td>
              </tr>
            )}
          </tbody>
        </table>
      )}

      <div style={{ marginTop: '28px', padding: '16px', border: '1px solid #ddd', borderRadius: '6px' }}>
        <h3 style={{ marginTop: 0 }}>Firewall Policy Revisions</h3>
        {policyRevisions.length === 0 ? (
          <p style={{ color: '#666', fontSize: '0.9em' }}>No policy revisions applied yet.</p>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '8px' }}>
            {policyRevisions.map((rev) => (
              <div key={rev.revision_id} style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', padding: '8px', border: '1px solid #eee', borderRadius: '4px' }}>
                <div>
                  <strong>Rev #{rev.revision_number}</strong> &middot; <span>{rev.state}</span> &middot; <span style={{ fontSize: '0.85em', color: '#666' }}>Node {rev.node_id}</span>
                </div>
                <div style={{ display: 'flex', gap: '8px' }}>
                  {rev.state === 'pending_confirm' && (
                    <button type="button" onClick={() => void api.confirmSecurityPolicy(rev.revision_id).then(loadRules)}>
                      Confirm Policy
                    </button>
                  )}
                  {(rev.state === 'pending_confirm' || rev.state === 'confirmed') && (
                    <button type="button" onClick={() => void api.rollbackSecurityPolicy(rev.revision_id).then(loadRules)}>
                      Rollback Policy
                    </button>
                  )}
                </div>
              </div>
            ))}
          </div>
        )}
      </div>

      <div style={{ marginTop: '20px', padding: '16px', border: '1px solid #ddd', borderRadius: '6px' }}>
        <h3 style={{ marginTop: 0 }}>Scoped Secret Rotation</h3>
        <form onSubmit={handleRotateSecret} style={{ display: 'flex', flexWrap: 'wrap', gap: '8px', marginBottom: '12px' }}>
          <input aria-label="Node ID" placeholder="Node UUID" value={rotNodeId} onChange={(e) => setRotNodeId(e.target.value)} required />
          <select aria-label="Secret Scope" value={rotScope} onChange={(e) => setRotScope(e.target.value)}>
            <option value="service_token">service_token</option>
            <option value="db_credential">db_credential</option>
            <option value="webhook_secret">webhook_secret</option>
          </select>
          <input aria-label="Target Name" placeholder="alert-webhook" value={rotTarget} onChange={(e) => setRotTarget(e.target.value)} required />
          <input aria-label="New Secret" type="password" placeholder="New secret (min 12 chars)" value={rotSecret} onChange={(e) => setRotSecret(e.target.value)} required minLength={12} />
          <button type="submit">Rotate Secret</button>
        </form>
        {rotations.length === 0 ? (
          <p style={{ color: '#666', fontSize: '0.9em' }}>No secret rotations recorded.</p>
        ) : (
          <div style={{ display: 'flex', flexDirection: 'column', gap: '6px' }}>
            {rotations.map((rot) => (
              <div key={rot.rotation_id} style={{ fontSize: '0.9em', padding: '6px', border: '1px solid #eee' }}>
                <strong>{rot.secret_scope}:{rot.target_name}</strong> &middot; {rot.state} &middot; Recovery point: <code>{rot.recovery_point_id.slice(0, 8)}</code>
              </div>
            ))}
          </div>
        )}
      </div>
      <TenantIsolationPanel />
      <SecurityCompliancePanel />
    </div>
  );
}
