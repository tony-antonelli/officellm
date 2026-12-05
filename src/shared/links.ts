export const REPO_URL = 'https://github.com/tony-antonelli/officellm';
export const GUIDE_URL = `${REPO_URL}#readme`;

export const feedbackUrl = (version: string, platform: string) => {
  const body = `\n\n---\nOfficeLLM ${version || '?'} · ${platform}`;
  return `${REPO_URL}/issues/new?body=${encodeURIComponent(body)}`;
};
