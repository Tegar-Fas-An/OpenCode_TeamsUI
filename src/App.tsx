import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import './style.css';

interface Session {
  id: string;
  title: string | null;
}

function App() {
  const [sessions, setSessions] = useState<Session[]>([]);
  const [selectedSession, setSelectedSession] = useState<Session | null>(null);
  const [inputText, setInputText] = useState('');
  const [error, setError] = useState('');
  const [status, setStatus] = useState('');

  useEffect(() => {
    loadSessions();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const loadSessions = async () => {
    setError('');
    try {
      const result = await invoke<Session[]>('get_sessions');
      setSessions(result || []);
      setStatus(`Terhubung - ${result?.length ?? 0} sesi ditemukan`);
    } catch (e) {
      setError(`Gagal memuat sesi: ${String(e)}`);
      setStatus('');
    }
  };

  const handleSendPrompt = async () => {
    if (!selectedSession || !inputText.trim()) return;

    setError('');
    try {
      await invoke('send_prompt', {
        sessionId: selectedSession.id,
        text: inputText,
      });
      setStatus('Pesan terkirim');
      setInputText('');
    } catch (e) {
      setError(`Gagal kirim pesan: ${String(e)}`);
    }
  };

  const sessionTitle = (s: Session) => s.title?.trim() || '(tanpa judul)';

  return (
    <div className="layout">
      {/* Sidebar */}
      <div className="sidebar">
        <div className="sidebar-header">
          <h1>Sessions</h1>
          <button className="btn-refresh" onClick={loadSessions}>
            Refresh
          </button>
        </div>
        <ul className="session-list">
          {sessions.length === 0 ? (
            <li className="empty-note">Tidak ada sesi</li>
          ) : (
            sessions.map((session) => (
              <li key={session.id}>
                <button
                  className={`session-item ${
                    selectedSession?.id === session.id ? 'active' : ''
                  }`}
                  onClick={() => setSelectedSession(session)}
                  title={sessionTitle(session)}
                >
                  {sessionTitle(session)}
                </button>
              </li>
            ))
          )}
        </ul>
      </div>

      {/* Main area */}
      <div className="chat-area">
        <div className="chat-header">
          <h2>
            {selectedSession ? sessionTitle(selectedSession) : 'Pilih sesi dari sidebar'}
          </h2>
        </div>

        {error && <div className="status-bar">{error}</div>}
        {!error && status && <div className="status-bar ok">{status}</div>}

        <div className="chat-body">
          <p>Konten chat akan muncul di sini</p>
        </div>

        <div className="chat-input-bar">
          <input
            type="text"
            value={inputText}
            onChange={(e) => setInputText(e.target.value)}
            onKeyDown={(e) => e.key === 'Enter' && handleSendPrompt()}
            placeholder="Tulis pesan..."
          />
          <button
            className="btn-send"
            onClick={handleSendPrompt}
            disabled={!selectedSession || !inputText.trim()}
          >
            Send
          </button>
        </div>
      </div>
    </div>
  );
}

export default App;
