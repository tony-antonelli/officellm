import type { Bindings } from './env';

export type NotifyKind = 'mention' | 'reply' | 'comment' | 'reaction';

export type Notice = {
  userId: string;
  projectId: string;
  projectName: string;
  commentId: string;
  actor: { id: string; name: string };
  kind: NotifyKind;
  path: string;
  excerpt: string;
  mail?: { line: number; quote: string; full: string; thread: string };
};

const MENTION = /@\[([^\]\n]{1,80})\]\((user|agent):([A-Za-z0-9_.:-]{1,80})\)/g;

export type Mention = { kind: 'user' | 'agent'; id: string; name: string };

export function parseMentions(body: string): Mention[] {
  const seen = new Set<string>();
  const out: Mention[] = [];
  for (const m of body.matchAll(MENTION)) {
    const key = `${m[2]}:${m[3]}`;
    if (seen.has(key)) continue;
    seen.add(key);
    out.push({ kind: m[2] as Mention['kind'], id: m[3], name: m[1] });
  }
  return out;
}

export const plainBody = (body: string) => body.replace(MENTION, (_, name: string) => `@${name}`);

const EMAIL_KINDS: NotifyKind[] = ['mention', 'reply'];

const escape = (s: string) => s.replace(/[&<>"']/g, (ch) => `&#${ch.charCodeAt(0)};`);

function subject(n: Notice) {
  if (n.kind === 'mention') return `${n.actor.name} đã nhắc đến bạn trong ${n.projectName}`;
  if (n.kind === 'reply') return `${n.actor.name} đã trả lời bình luận trong ${n.projectName}`;
  if (n.kind === 'reaction') return `${n.actor.name} đã bày tỏ cảm xúc với bình luận của bạn`;
  return `${n.actor.name} đã bình luận trong ${n.projectName}`;
}

const PAGE = /^(?:Page|Trang) (\S+) · /;

function where(n: Notice) {
  const file = n.path.split('/').pop() ?? n.path;
  const quote = n.mail?.quote ?? '';
  const page = quote.match(PAGE);
  if (page) return `${file} · trang ${page[1]}`;
  return n.mail?.line ? `${file} · dòng ${n.mail.line}` : file;
}

export function renderMail(n: Notice, base = '') {
  const title = subject(n);
  const quote = (n.mail?.quote ?? '').replace(PAGE, '');
  const body = n.mail?.full || n.excerpt;
  const thread = n.mail?.thread ?? '';
  const loc = where(n);
  const open = base && n.projectId && n.commentId ? `${base}/open/comment?p=${encodeURIComponent(n.projectId)}&c=${encodeURIComponent(n.commentId)}` : '';
  const text = [
    title, '', `${n.projectName} · ${loc}`,
    ...(quote ? ['', `> ${quote}`] : []),
    ...(thread ? ['', `Bình luận gốc: ${thread}`] : []),
    '', `${n.actor.name}: ${body}`, '',
    open ? `Trả lời: ${open}` : 'Mở OfficeLLM để xem và trả lời.',
    'Tắt email: chuông thông báo trong OfficeLLM → bỏ chọn “Gửi email…”.',
  ].join('\n');
  const para = (s: string) => escape(s).replace(/\n/g, '<br>');
  const verb = n.kind === 'mention' ? 'đã nhắc đến bạn' : n.kind === 'reply' ? 'đã trả lời' : n.kind === 'reaction' ? 'đã bày tỏ cảm xúc' : 'đã bình luận';
  const font = "-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif";
  const html = `<!doctype html><html><body style="margin:0;padding:0;background:#ffffff">
<div style="max-width:520px;margin:0 auto;padding:32px 20px;font-family:${font};font-size:14px;line-height:1.6;color:#24292f">
${base ? `<p style="margin:0 0 24px"><img src="${escape(base)}/assets/logo.png" width="28" height="28" alt="OfficeLLM" style="display:block;border:0;border-radius:6px"></p>` : ''}
<p style="margin:0 0 20px;font-size:13px;color:#57606a"><b style="color:#24292f">${escape(n.actor.name)}</b> ${verb} trong <b style="color:#24292f">${escape(n.projectName)}</b></p>
<p style="margin:0 0 6px;font-size:12px;color:#8c959f;font-family:ui-monospace,SFMono-Regular,Menlo,monospace">${escape(loc)}</p>
${quote ? `<p style="margin:0 0 16px;padding-left:12px;border-left:2px solid #d0d7de;color:#57606a">${para(quote)}</p>` : ''}
${thread ? `<p style="margin:0 0 16px;color:#57606a">${para(thread)}</p>` : ''}
<p style="margin:0 0 24px">${para(body)}</p>
${open ? `<p style="margin:0 0 28px"><a href="${escape(open)}" style="display:inline-block;padding:8px 16px;border-radius:6px;background:#24292f;color:#ffffff;font-size:13px;font-weight:600;text-decoration:none">Trả lời</a></p>` : ''}
<p style="margin:0;padding-top:16px;border-top:1px solid #eaeef2;font-size:12px;color:#8c959f">Trả lời trong OfficeLLM. Tắt email ở chuông thông báo trong ứng dụng.</p>
</div></body></html>`;
  return { subject: title, text, html };
}

export async function sendMail(env: Bindings, to: string, n: Notice) {
  if (!env.RESEND_API_KEY || !env.RESEND_FROM) return false;
  const m = renderMail(n, env.PUBLIC_URL ?? '');
  const res = await fetch('https://api.resend.com/emails', {
    method: 'POST',
    headers: { authorization: `Bearer ${env.RESEND_API_KEY}`, 'content-type': 'application/json' },
    body: JSON.stringify({ from: env.RESEND_FROM, to: [to], subject: m.subject, text: m.text, html: m.html }),
  });
  return res.ok;
}

export async function deliver(env: Bindings, notices: Notice[]) {
  if (notices.length === 0) return;
  const now = Date.now();
  await env.DB.batch(notices.map((n) => env.DB.prepare(
    'INSERT INTO notifications (id, user_id, project_id, comment_id, actor_id, actor_name, kind, project_name, path, excerpt, read_at, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, NULL, ?)',
  ).bind(crypto.randomUUID(), n.userId, n.projectId, n.commentId, n.actor.id, n.actor.name, n.kind, n.projectName, n.path, n.excerpt, now)));
  const mailable = notices.filter((n) => EMAIL_KINDS.includes(n.kind));
  if (mailable.length === 0 || !env.RESEND_API_KEY || !env.RESEND_FROM) return;
  const ids = [...new Set(mailable.map((n) => n.userId))];
  const rows = await env.DB.prepare(
    `SELECT u.id, u.email, COALESCE(p.email, 1) AS wants FROM users u LEFT JOIN notify_prefs p ON p.user_id = u.id WHERE u.id IN (${ids.map(() => '?').join(',')})`,
  ).bind(...ids).all<{ id: string; email: string | null; wants: number }>();
  const to = new Map(rows.results.filter((r) => r.email && r.wants === 1).map((r) => [r.id, r.email as string]));
  await Promise.all(mailable.filter((n) => to.has(n.userId)).map((n) => sendMail(env, to.get(n.userId) as string, n).catch(() => false)));
}

export type InviteMail = { token: string; role: string; project: string; inviter: string; invitee: string | null; expiresAt: number };

const ROLE_VI: Record<string, string> = { editor: 'chỉnh sửa', commenter: 'bình luận', viewer: 'xem' };

export function renderInviteMail(m: InviteMail, base = '') {
  const title = `${m.inviter} mời bạn tham gia ${m.project}`;
  const open = `${base}/open/invite?t=${encodeURIComponent(m.token)}`;
  const role = ROLE_VI[m.role] ?? m.role;
  const until = new Date(m.expiresAt).toLocaleDateString('vi-VN', { timeZone: 'Asia/Ho_Chi_Minh' });
  const hello = m.invitee ? `Chào ${m.invitee},` : 'Chào bạn,';
  const text = [
    title, '', hello, '',
    `${m.inviter} mời bạn cùng làm dự án “${m.project}” trên OfficeLLM với quyền ${role}.`, '',
    `Mở dự án: ${open}`, '',
    `Lời mời có hiệu lực đến ${until} và chỉ dùng được với tài khoản OfficeLLM đăng nhập bằng email này.`,
    'Chưa có OfficeLLM? Tải tại https://officellm.vn/download',
  ].join('\n');
  const font = "-apple-system,BlinkMacSystemFont,'Segoe UI',Helvetica,Arial,sans-serif";
  const html = `<!doctype html><html><body style="margin:0;padding:0;background:#ffffff">
<div style="max-width:520px;margin:0 auto;padding:32px 20px;font-family:${font};font-size:14px;line-height:1.6;color:#24292f">
${base ? `<p style="margin:0 0 24px"><img src="${escape(base)}/assets/logo.png" width="28" height="28" alt="OfficeLLM" style="display:block;border:0;border-radius:6px"></p>` : ''}
<p style="margin:0 0 8px;font-size:18px;font-weight:600">${escape(title)}</p>
<p style="margin:0 0 16px;color:#57606a">${escape(hello)}</p>
<p style="margin:0 0 24px"><b>${escape(m.inviter)}</b> mời bạn cùng làm dự án <b>${escape(m.project)}</b> trên OfficeLLM với quyền <b>${escape(role)}</b>.</p>
<p style="margin:0 0 28px"><a href="${escape(open)}" style="display:inline-block;padding:10px 20px;border-radius:8px;background:#2f5bea;color:#ffffff;font-size:14px;font-weight:600;text-decoration:none">Mở dự án</a></p>
<p style="margin:0 0 8px;font-size:12px;color:#8c959f">Lời mời có hiệu lực đến ${escape(until)} và chỉ dùng được với tài khoản OfficeLLM đăng nhập bằng email này.</p>
<p style="margin:0;padding-top:16px;border-top:1px solid #eaeef2;font-size:12px;color:#8c959f">Chưa có OfficeLLM? <a href="https://officellm.vn/download" style="color:#2f5bea">Tải về</a>, đăng nhập bằng email này rồi bấm lại nút Mở dự án.</p>
</div></body></html>`;
  return { subject: title, text, html };
}

export async function sendInviteMail(env: Bindings, to: string, m: InviteMail) {
  if (!env.RESEND_API_KEY || !env.RESEND_FROM) return false;
  const mail = renderInviteMail(m, env.PUBLIC_URL ?? '');
  const res = await fetch('https://api.resend.com/emails', {
    method: 'POST',
    headers: { authorization: `Bearer ${env.RESEND_API_KEY}`, 'content-type': 'application/json' },
    body: JSON.stringify({ from: env.RESEND_FROM, to: [to], subject: mail.subject, text: mail.text, html: mail.html }),
  });
  return res.ok;
}
