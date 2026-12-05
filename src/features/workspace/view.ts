export type View = { kind: 'chat'; conv: string | null } | { kind: 'truth' } | { kind: 'resources' } | { kind: 'history' } | { kind: 'skills' } | { kind: 'plugins' } | { kind: 'source'; file?: string; line?: number; nonce?: number };

export const activeConversation = (v: View) => (v.kind === 'chat' ? v.conv : null);
