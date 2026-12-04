import { createContext, useContext } from 'react';

export type SettingsPage = 'account' | 'agents' | 'skills' | 'llms' | 'language' | 'data' | 'about';

export const OpenSettings = createContext<(page?: SettingsPage) => void>(() => {});

export const useOpenSettings = () => useContext(OpenSettings);
