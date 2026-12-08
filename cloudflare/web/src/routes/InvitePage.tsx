import { useNavigate, useSearch } from '@tanstack/react-router';
import { useEffect, useState } from 'react';
import { acceptInvite, ApiError, Unauthorized } from '../api';
import { t } from '../i18n';
import { Center } from './PreviewTab';

export function InvitePage() {
  const { token } = useSearch({ from: '/invite' });
  const navigate = useNavigate();
  const [error, setError] = useState('');

  useEffect(() => {
    if (!token) { setError(t.inviteExpired); return; }
    acceptInvite(token)
      .then((p) => navigate({ to: '/p/$id', params: { id: p.id }, search: { tab: 'preview' }, replace: true }))
      .catch((e) => {
        if (e instanceof Unauthorized) {
          sessionStorage.setItem('olm_invite', token);
          window.location.assign('/app/login');
        } else if (e instanceof ApiError && e.code === 'invite_wrong_account') setError(t.inviteWrong(''));
        else setError(e instanceof ApiError && e.status === 410 ? t.inviteExpired : t.failed);
      });
  }, [token]);

  return <Center>{error ? <span>{error} <a href="/app/" className="text-accent">{t.back}</a></span> : t.accepting}</Center>;
}
