import { createContext, useContext } from 'react';

export type SettingsPage = 'account' | 'agents' | 'skills' | 'llms' | 'appearance' | 'language' | 'data' | 'about';

export const OpenSettings = createContext<(page?: SettingsPage) => void>(() => {});

export const useOpenSettings = () => useContext(OpenSettings);
