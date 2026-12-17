import { LanguageSelect } from '../../localization/LanguageSelect';
import { useBrand } from '../../branding';
import { t } from '../../localization';
import React, { useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { api } from '../../api';
import { SessionManager } from '../../auth/session';

export const LoginView: React.FC = () => {
  const [username, setUsername] = useState('');
  const [password, setPassword] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [isLoading, setIsLoading] = useState(false);
  const navigate = useNavigate();
  const brand = useBrand();

  const handleLogin = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setIsLoading(true);

    try {
      await api.login({ username, password });
      SessionManager.markAuthenticated();
      navigate('/');
    } catch (e: any) {
      setError(e?.response?.data?.error?.message || e?.response?.data?.error || e.message || 'Login failed');
    } finally {
      setIsLoading(false);
    }
  };

  return (
    <div className="min-h-screen flex items-center justify-center bg-gray-50 dark:bg-gray-900 py-12 px-4 sm:px-6 lg:px-8">
      <div className="max-w-md w-full space-y-8">
        <div>
          <div className="flex items-center justify-between"><span className="flex items-center gap-2 font-semibold dark:text-white">{brand.logo_url && <img src={brand.logo_url} alt="" className="h-8 w-8 object-contain" />}{brand.brand_name}</span><LanguageSelect /></div>
          <h2 className="mt-6 text-center text-3xl font-extrabold text-gray-900 dark:text-white">{t("Sign in to your account")}</h2>
        </div>
        <form className="mt-8 space-y-6" onSubmit={handleLogin}>
          {error && <div className="text-red-500 text-sm text-center">{error}</div>}

          <div className="rounded-md shadow-sm -space-y-px">
            <>
              <div>
                <input
                  name="username"
                  type="text"
                  required
                  className="appearance-none rounded-none relative block w-full px-3 py-2 border border-gray-300 placeholder-gray-500 text-gray-900 rounded-t-md focus:outline-none focus:ring-blue-500 focus:border-blue-500 focus:z-10 sm:text-sm"
                  placeholder={t('Username')} aria-label={t('Username')}
                  value={username}
                  onChange={(e) => setUsername(e.target.value)}
                />
              </div>
              <div>
                <input
                  name="password"
                  type="password"
                  required
                  className="appearance-none rounded-none relative block w-full px-3 py-2 border border-gray-300 placeholder-gray-500 text-gray-900 rounded-b-md focus:outline-none focus:ring-blue-500 focus:border-blue-500 focus:z-10 sm:text-sm"
                  placeholder={t('Password')} aria-label={t('Password')}
                  value={password}
                  onChange={(e) => setPassword(e.target.value)}
                />
              </div>
            </>
          </div>

          <div>
            <button
              type="submit"
              disabled={isLoading}
              className="group relative w-full flex justify-center py-2 px-4 border border-transparent text-sm font-medium rounded-md text-white brand-button focus:outline-none focus:ring-2 focus:ring-offset-2 focus:ring-blue-500"
            >
              {isLoading ? t('Signing in...') : t('Sign in')}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};

export default LoginView;
