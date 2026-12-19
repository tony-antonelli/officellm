import { createContext, useContext } from 'react';

export type SettingsPage = 'account' | 'agents' | 'skills' | 'plugins' | 'llms' | 'appearance' | 'language' | 'remote' | 'memory' | 'data' | 'about' | 'developer';

export const OpenSettings = createContext<(page?: SettingsPage) => void>(() => {});

export const useOpenSettings = () => useContext(OpenSettings);
