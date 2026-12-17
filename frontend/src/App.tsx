import { lazy, Suspense, useSyncExternalStore } from 'react';
import { getLocale, subscribeLocale } from './localization';
import { BrowserRouter, Routes, Route, Navigate } from 'react-router-dom';
import { DashboardLayout } from './components/layout/DashboardLayout';
import { ProtectedRoute } from './components/layout/ProtectedRoute';
const Dashboard = lazy(() => import('./views/Dashboard').then(module => ({ default: module.Dashboard })));
const WebsitesView = lazy(() => import('./views/Websites'));
const DatabasesView = lazy(() => import('./views/Databases'));
const DnsView = lazy(() => import('./views/Dns'));
const MailView = lazy(() => import('./views/Mail'));
const BackupsView = lazy(() => import('./views/Backups'));
const FilesView = lazy(() => import('./views/Files'));
const CronView = lazy(() => import('./views/Cron'));
const SecurityRulesUI = lazy(() => import('./views/Security'));
const AdministrationView = lazy(() => import('./views/Administration'));
const NodesView = lazy(() => import('./views/Nodes'));
const JobsView = lazy(() => import('./views/Jobs'));
const ContainersView = lazy(() => import('./views/Containers'));
const DeploymentsView = lazy(() => import('./views/Deployments'));
const WordPressView = lazy(() => import('./views/WordPress'));
const MigrationsView = lazy(() => import('./views/Migrations'));
const ObservabilityView = lazy(() => import('./views/Observability'));
const StatusPageView = lazy(() => import('./views/StatusPage'));
const LoginView = lazy(() => import('./views/Login'));

function App() {
  useSyncExternalStore(subscribeLocale, getLocale, getLocale);
  return (
    <Suspense fallback={<div role="status">Loading...</div>}>
    <BrowserRouter>
      <Routes>
        <Route path="/login" element={<LoginView />} />
        <Route path="/status/:slug" element={<StatusPageView />} />

        <Route element={<ProtectedRoute />}>
          <Route path="/" element={<DashboardLayout><Dashboard /></DashboardLayout>} />
          <Route path="/websites" element={<DashboardLayout><WebsitesView /></DashboardLayout>} />
          <Route path="/databases" element={<DashboardLayout><DatabasesView /></DashboardLayout>} />
          <Route path="/dns" element={<DashboardLayout><DnsView /></DashboardLayout>} />
          <Route path="/mail" element={<DashboardLayout><MailView /></DashboardLayout>} />
          <Route path="/backups" element={<DashboardLayout><BackupsView /></DashboardLayout>} />
          <Route path="/files" element={<DashboardLayout><FilesView /></DashboardLayout>} />
          <Route path="/cron" element={<DashboardLayout><CronView /></DashboardLayout>} />
          <Route path="/security" element={<DashboardLayout><SecurityRulesUI /></DashboardLayout>} />
          <Route path="/administration" element={<DashboardLayout><AdministrationView /></DashboardLayout>} />
          <Route path="/nodes" element={<DashboardLayout><NodesView /></DashboardLayout>} />
          <Route path="/jobs" element={<DashboardLayout><JobsView /></DashboardLayout>} />
          <Route path="/containers" element={<DashboardLayout><ContainersView /></DashboardLayout>} />
          <Route path="/deployments" element={<DashboardLayout><DeploymentsView /></DashboardLayout>} />
          <Route path="/wordpress" element={<DashboardLayout><WordPressView /></DashboardLayout>} />
          <Route path="/migrations" element={<DashboardLayout><MigrationsView /></DashboardLayout>} />
          <Route path="/observability" element={<DashboardLayout><ObservabilityView /></DashboardLayout>} />
        </Route>

        <Route path="*" element={<Navigate to="/" replace />} />
      </Routes>
    </BrowserRouter>
    </Suspense>
  );
}

export default App;
