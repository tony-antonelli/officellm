// Hai màn hình: Trang chủ (kiểu Word: tạo mới, dự án gần đây) và Không gian dự án.
import { useEffect, useState } from 'react';
import { api, type Llm } from './lib/api';
import Home from './components/Home';
import Workspace from './components/Workspace';

export default function App() {
  const [project, setProject] = useState<string | null>(() => sessionStorage.getItem('officellm.project'));
  const [llms, setLlms] = useState<Llm[]>([]);

  useEffect(() => { api.detectLlms().then(setLlms).catch(() => setLlms([])); }, []);
  useEffect(() => {
    if (project) sessionStorage.setItem('officellm.project', project);
    else sessionStorage.removeItem('officellm.project');
  }, [project]);
  // chặn trình duyệt tự zoom cả trang khi pinch ngoài vùng PDF
  useEffect(() => {
    const h = (e: WheelEvent) => { if (e.ctrlKey && !(e.target as HTMLElement)?.closest?.('.pdf-container')) e.preventDefault(); };
    window.addEventListener('wheel', h, { passive: false });
    return () => window.removeEventListener('wheel', h);
  }, []);

  return project
    ? <Workspace key={project} path={project} llms={llms} onHome={() => setProject(null)} />
    : <Home llms={llms} onOpen={setProject} />;
}
