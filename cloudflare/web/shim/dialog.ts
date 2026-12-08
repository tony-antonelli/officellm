export const message = async (text: string) => { window.alert(text); };
export const ask = async (text: string) => window.confirm(text);
export const confirm = ask;
export const open = async () => null;
export const save = async () => null;
