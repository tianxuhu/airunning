import { useEffect, useState } from "react";
import { Link, NavLink, Route, Routes } from "react-router-dom";
import FirstRunWizard from "./components/FirstRunWizard";
import { api, type SetupStatus } from "./api";
import Chat from "./routes/Chat";
import Models from "./routes/Models";
import Settings from "./routes/Settings";
import Status from "./routes/Status";

export default function App() {
  const [setup, setSetup] = useState<SetupStatus | null>(null);
  const [wizardDone, setWizardDone] = useState(false);

  useEffect(() => {
    api.setupStatus().then(setSetup).catch(() => setSetup(null));
  }, []);

  // 任意路由都需要先看到 setup；首启展示向导
  const showWizard = setup && setup.is_first_run && !wizardDone;

  return (
    <div className="app">
      <aside className="sidebar">
        <div className="brand">
          <span className="logo">AR</span>
          <div>
            <div className="brand-name">AIRunning</div>
            <div className="brand-sub">本地大模型运行平台</div>
          </div>
        </div>
        <nav>
          <NavLink to="/" end>总览</NavLink>
          <NavLink to="/chat">对话</NavLink>
          <NavLink to="/models">模型</NavLink>
          <NavLink to="/settings">设置</NavLink>
        </nav>
        <div className="footer">
          <Link to="https://github.com/" target="_blank" rel="noreferrer">v0.5.0</Link>
        </div>
      </aside>
      <main className="main">
        <Routes>
          <Route path="/" element={<Status />} />
          <Route path="/chat" element={<Chat />} />
          <Route path="/models" element={<Models />} />
          <Route path="/settings" element={<Settings />} />
        </Routes>
      </main>

      {showWizard && (
        <FirstRunWizard
          status={setup}
          onDone={() => {
            setWizardDone(true);
            // 重新拉一次 setup 状态
            api.setupStatus().then(setSetup).catch(() => {});
          }}
        />
      )}
    </div>
  );
}
