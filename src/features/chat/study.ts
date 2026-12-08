import type { LearnSource } from '../../shared/types';

export type StudyTool = 'guide' | 'brief' | 'faq' | 'timeline' | 'glossary' | 'cards' | 'quiz' | 'map';
export type StudyKind = 'cards' | 'quiz' | 'map' | 'timeline';

export const STUDY_TOOLS: StudyTool[] = ['guide', 'brief', 'faq', 'timeline', 'glossary', 'cards', 'quiz', 'map'];

export type Card = { front: string; back: string };
export type Question = { q: string; options: string[]; answer: number; explain: string };
export type MapNode = { label: string; children: MapNode[] };
export type Moment = { when: string; what: string; why: string };
export type StudyData =
  | { title: string; cards: Card[] }
  | { title: string; questions: Question[] }
  | { title: string; nodes: MapNode[] }
  | { title: string; events: Moment[]; note: string };

const KINDS: Record<string, StudyKind> = { 'study-cards': 'cards', 'study-quiz': 'quiz', 'study-map': 'map', 'study-timeline': 'timeline' };
const MAX_DEPTH = 4;

export const studyKind = (lang: string | undefined): StudyKind | null => KINDS[String(lang ?? '').trim().toLowerCase()] ?? null;

const str = (v: unknown) => (typeof v === 'string' ? v.trim() : '');

const nodes = (v: unknown, depth: number): MapNode[] => {
  if (!Array.isArray(v) || depth > MAX_DEPTH) return [];
  return v
    .map((n) => (typeof n === 'string' ? { label: n.trim(), children: [] } : { label: str(n?.label), children: nodes(n?.children, depth + 1) }))
    .filter((n) => n.label);
};

const parse = (text: string): unknown => {
  const raw = String(text ?? '').trim();
  try {
    return JSON.parse(raw);
  } catch {
    try {
      return JSON.parse(raw.replace(/,\s*([}\]])/g, '$1'));
    } catch {
      return null;
    }
  }
};

export function readStudy(text: string): StudyData | null {
  const v = parse(text) as Record<string, unknown> | null;
  if (!v || typeof v !== 'object') return null;
  const title = str(v.title);
  if (Array.isArray(v.cards)) {
    const cards = v.cards.map((c) => ({ front: str(c?.front), back: str(c?.back) })).filter((c) => c.front && c.back);
    return cards.length ? { title, cards } : null;
  }
  if (Array.isArray(v.questions)) {
    const questions = v.questions
      .map((q) => ({
        q: str(q?.q ?? q?.question),
        options: Array.isArray(q?.options) ? q.options.map(str).filter(Boolean) : [],
        answer: Number(q?.answer),
        explain: str(q?.explain),
      }))
      .filter((q) => q.q && q.options.length >= 2 && Number.isInteger(q.answer) && q.answer >= 0 && q.answer < q.options.length);
    return questions.length ? { title, questions } : null;
  }
  if (Array.isArray(v.events)) {
    const events = v.events.map((e) => ({ when: str(e?.when), what: str(e?.what), why: str(e?.why) })).filter((e) => e.what);
    return events.length ? { title, events, note: str(v.note) } : null;
  }
  if (Array.isArray(v.nodes)) {
    const list = nodes(v.nodes, 1);
    return list.length ? { title, nodes: list } : null;
  }
  return null;
}

const CITE = 'Cite with [[cite|SOURCE|PLACE|QUOTE]] exactly as in your other answers.';

const TASKS: Record<StudyTool, string> = {
  guide: `Write a study guide for the material: the key ideas grouped by section, a short "What to remember" list, then 5 self-check questions with one-line answers. Use headings and bullet lists. ${CITE}`,
  brief: `Write a briefing: a one-paragraph overview, then the 5 to 8 most important points, one or two sentences each. ${CITE}`,
  faq: `Write an FAQ of 8 to 10 questions a learner would ask about the material, each answered in 2 or 3 sentences. ${CITE}`,
  timeline: 'Build a timeline of the events, steps or stages in the material, in order. Reply with one short sentence, then a fenced code block whose language tag is study-timeline, holding only JSON: {"title": string, "note": string, "events": [{"when": string, "what": string, "why": string}]}. when: a date, period or stage label, under 6 words. what: what happened, under 25 words. why: why it matters, under 25 words, ending with its [[cite|SOURCE|PLACE|QUOTE]] citation. If the material has no chronology, give the logical sequence of the process and say so in note; otherwise leave note empty. Keep every string on one line and the JSON valid.',
  glossary: `Build a glossary of 10 to 20 key terms as a table with the columns Term and Meaning (in plain words), sorted alphabetically. ${CITE}`,
  cards: 'Make 12 flashcards. Reply with one short sentence, then a fenced code block whose language tag is study-cards, holding only JSON: {"title": string, "cards": [{"front": string, "back": string}]}. front: a question or a term, under 15 words. back: the answer, under 40 words, ending with its [[cite|SOURCE|PLACE|QUOTE]] citation. Keep every string on one line and the JSON valid.',
  quiz: 'Make an 8-question multiple-choice quiz. Reply with one short sentence, then a fenced code block whose language tag is study-quiz, holding only JSON: {"title": string, "questions": [{"q": string, "options": [4 strings], "answer": index of the correct option from 0 to 3, "explain": string}]}. Exactly one option is correct; vary its position. explain: why it is correct, under 40 words, ending with its [[cite|SOURCE|PLACE|QUOTE]] citation. Keep every string on one line and the JSON valid.',
  map: 'Draw a mind map of the material. Reply with one short sentence, then a fenced code block whose language tag is study-map, holding only JSON: {"title": string, "nodes": [{"label": string, "children": [same shape]}]}. At most 3 levels below the title, 3 to 7 children per node, labels under 6 words, no citations inside the JSON. Keep the JSON valid.',
};

const TUTOR = 'Tutor mode: do not hand me the full answer at once. Ask one guiding question at a time, wait for my reply, give a hint when I am stuck, correct me gently, and confirm with a citation once I get it. Keep every turn short.';

const scope = (source?: LearnSource) => (source ? `Work only from this source: ${source.path}.` : "Work from the whole project and its trusted sources.");
const language = (lang: string) => `Write in ${lang === 'en' ? 'English' : 'Vietnamese'}.`;

export const toolPrompt = (tool: StudyTool, lang: string, source?: LearnSource) =>
  [scope(source), TASKS[tool], 'The usual length limit does not apply to this request.', language(lang)].join('\n\n');

export const customPrompt = (task: string, lang: string, source?: LearnSource) =>
  [scope(source), task.trim(), CITE, language(lang)].join('\n\n');

export const withTutor = (prompt: string, on: boolean) => (on ? `${TUTOR}\n\n${prompt}` : prompt);
