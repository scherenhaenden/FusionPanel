import { BrowserRouter, Routes, Route, Navigate } from 'react-router-dom';
import { DashboardLayout } from './components/layout/DashboardLayout';
import { ProtectedRoute } from './components/layout/ProtectedRoute';
import { Dashboard } from './views/Dashboard';
import WebsitesView from './views/Websites';
import DatabasesView from './views/Databases';
import DnsView from './views/Dns';
import MailView from './views/Mail';
import BackupsView from './views/Backups';
import FilesView from './views/Files';
import CronView from './views/Cron';
import SecurityRulesUI from './views/Security';
import AdministrationView from './views/Administration';
import NodesView from './views/Nodes';
import JobsView from './views/Jobs';
import ContainersView from './views/Containers';
import DeploymentsView from './views/Deployments';
import WordPressView from './views/WordPress';
import MigrationsView from './views/Migrations';
import ObservabilityView from './views/Observability';
import StatusPageView from './views/StatusPage';
import LoginView from './views/Login';

function App() {
  return (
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
  );
}

export default App;
