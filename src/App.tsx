import { useState, useEffect, useRef } from 'react';
import { invoke, Channel } from '@tauri-apps/api/core';
import ReactMarkdown from 'react-markdown';
import remarkGfm from 'remark-gfm';
import './style.css';

interface Session {
  id: string;
  title: string;
}

interface MessagePart {
  kind: string;
  text: string;
  tool_name?: string | null;
  tool_input?: string | null;
  tool_output?: string | null;
}

interface ChatMessage {
  id: string;
  role: string;
  parts: MessagePart[];
  created: number;
  finished: boolean;
}

interface ModelOption {
  id: string;
  provider_id: string;
  name: string;
}

interface ServerEvent {
  type: string;
  session_id?: string;
  message_id?: string;
  text?: string;
  tool?: string;
  input?: string;
  agent?: string;
  title?: string;
  event_type?: string;
}

interface Activity {
  sessionId: string;
  messageId: string;
  kind: 'reasoning' | 'tool' | 'step';
  toolName?: string;
  text: string;
}

function formatTime(ms: number): string {
  if (!ms) return '';
  const d = new Date(ms);
  return d.toLocaleTimeString('id-ID', { hour: '2-digit', minute: '2-digit' });
}

// Bubble collapsible: bisa dibuka/tutup oleh user (dipakai untuk thought, tool, step)
interface CollapsiblePartProps {
  title: string;
  defaultOpen?: boolean;
  children: React.ReactNode;
}

function CollapsiblePart({ title, defaultOpen = false, children }: CollapsiblePartProps) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <div className="collapsible-part">
      <button className="collapsible-part-header" onClick={() => setOpen((o) => !o)}>
        <span className={`collapsible-part-arrow ${open ? 'open' : ''}`}>▶</span>
        <span className="collapsible-part-title">{title}</span>
      </button>
      {open && <div className="collapsible-part-body">{children}</div>}
    </div>
  );
}

// Bubble aktivitas realtime (thinking / tool / step) - collapsible + auto-scroll saat proses
interface CollapsibleActivityProps {
  activity: Activity;
  scrollRef: React.RefObject<HTMLDivElement | null>;
}

function CollapsibleActivity({ activity, scrollRef }: CollapsibleActivityProps) {
  const [open, setOpen] = useState(true);

  const title =
    activity.kind === 'reasoning'
      ? '💭 Thinking...'
      : activity.kind === 'tool'
        ? `🔧 Memanggil tool: ${activity.toolName || ''}`
        : `⚙️ ${activity.text || 'Step'}`;

  return (
    <div className="chat-activity">
      <button className="collapsible-part-header" onClick={() => setOpen((o) => !o)}>
        <span className={`collapsible-part-arrow ${open ? 'open' : ''}`}>▶</span>
        <strong className="collapsible-part-title">{title}</strong>
      </button>
      {open && (
        <div className="activity-body" ref={scrollRef}>
          {activity.kind === 'reasoning' && (
            <div className="activity-line">{activity.text}</div>
          )}
          {activity.kind === 'tool' && (
            <span className="activity-tool">{activity.toolName}</span>
          )}
          {activity.kind === 'step' && <span className="activity-line">{activity.text}</span>}
        </div>
      )}
    </div>
  );
}

function App() {
  const [sessions, setSessions] = useState<Session[]>([]);
  const [selectedSession, setSelectedSession] = useState<Session | null>(null);
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [inputText, setInputText] = useState('');
  const [error, setError] = useState('');
  const [status, setStatus] = useState('');
  const [loadingMessages] = useState(false);
  const [models, setModels] = useState<ModelOption[]>([]);
  const [selectedModel, setSelectedModel] = useState('');
  const [processing, setProcessing] = useState(false);
  const [streamingText, setStreamingText] = useState('');
  const [activity, setActivity] = useState<Activity | null>(null);
  const [autoScroll, setAutoScroll] = useState(true);
  const scrollRef = useRef<HTMLDivElement>(null);
  const activityScrollRef = useRef<HTMLDivElement>(null);
  const processingRef = useRef(false);
  const streamingRef = useRef('');
  const activityRef = useRef<Activity | null>(null);
  const autoScrollRef = useRef(true);

  // Sinkronkan ref dengan state (dipakai di callback event)
  useEffect(() => {
    processingRef.current = processing;
  }, [processing]);
  useEffect(() => {
    streamingRef.current = streamingText;
  }, [streamingText]);
  useEffect(() => {
    activityRef.current = activity;
  }, [activity]);
  useEffect(() => {
    autoScrollRef.current = autoScroll;
  }, [autoScroll]);

  // Fallback polling: kalau event stream tidak mengirim session.idle (bug di OpenCode),
  // polling pesan tiap 3 detik saat processing untuk memastikan jawaban tetap muncul
  useEffect(() => {
    if (!processing || !selectedSession) return;
    const interval = setInterval(() => {
      loadMessagesRef.current?.(selectedSession.id);
    }, 3000);
    return () => clearInterval(interval);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [processing, selectedSession]);

  // Auto-scroll dua-duanya (chat + isi proses/thinking) selama "Autoscroll ON"
  useEffect(() => {
    if (!autoScroll) return;
    // Scroll chat utama mengikuti kata terakhir
    if (scrollRef.current) {
      scrollRef.current.scrollTo({
        top: scrollRef.current.scrollHeight,
        behavior: 'smooth',
      });
    }
    // Scroll isi bubble proses (thinking realtime) juga
    if (activityScrollRef.current) {
      activityScrollRef.current.scrollTo({
        top: activityScrollRef.current.scrollHeight,
        behavior: 'smooth',
      });
    }
  }, [messages, streamingText, activity, processing, autoScroll]);

  useEffect(() => {
    loadSessions();
    loadModels();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Subscribe event stream sekali saat app mount
  useEffect(() => {
    let cancelled = false;

    const handleEvent = (evt: ServerEvent) => {
      if (cancelled) return;
      const sid = evt.session_id || '';

      switch (evt.type) {
        case 'TextDelta': {
          // Hanya tampilkan delta untuk sesi yang sedang dibuka & sedang proses
          if (sid !== selectedSessionRef.current?.id) return;
          streamingRef.current += evt.text || '';
          setStreamingText(streamingRef.current);
          // Bersihkan activity saat teks mulai mengalir
          activityRef.current = null;
          setActivity(null);
          break;
        }
        case 'ReasoningDelta': {
          if (sid !== selectedSessionRef.current?.id) return;
          const prev = activityRef.current;
          if (prev && prev.kind === 'reasoning') {
            const updated = { ...prev, text: prev.text + (evt.text || '') };
            activityRef.current = updated;
            setActivity(updated);
          } else {
            const next: Activity = {
              sessionId: sid,
              messageId: evt.message_id || '',
              kind: 'reasoning',
              text: evt.text || '',
            };
            activityRef.current = next;
            setActivity(next);
          }
          break;
        }
        case 'ToolCalled': {
          if (sid !== selectedSessionRef.current?.id) return;
          const next: Activity = {
            sessionId: sid,
            messageId: evt.message_id || '',
            kind: 'tool',
            toolName: evt.tool,
            text: '',
          };
          activityRef.current = next;
          setActivity(next);
          break;
        }
        case 'StepStarted': {
          if (sid !== selectedSessionRef.current?.id) return;
          const next: Activity = {
            sessionId: sid,
            messageId: evt.message_id || '',
            kind: 'step',
            text: evt.agent ? `Agent: ${evt.agent}` : '',
          };
          activityRef.current = next;
          setActivity(next);
          break;
        }
        case 'ExecutionStarted': {
          setProcessing(true);
          break;
        }
        case 'SessionIdle': {
          // Sesi selesai: bersihkan streaming & activity, reload pesan final
          if (sid === selectedSessionRef.current?.id) {
            streamingRef.current = '';
            setStreamingText('');
            activityRef.current = null;
            setActivity(null);
          }
          // Hanya matikan status processing kalau ini sesi yang sedang dibuka
          if (sid === selectedSessionRef.current?.id) {
            setProcessing(false);
            loadMessagesRef.current?.(sid);
          }
          break;
        }
        case 'SessionForked': {
          // Sesi baru muncul: refresh daftar sesi
          loadSessions();
          break;
        }
        case 'SessionRenamed': {
          // Update title di sidebar kalau sesi berubah nama
          setSessions((prev) =>
            prev.map((s) => (s.id === sid ? { ...s, title: evt.title || s.title } : s))
          );
          setSelectedSession((prev) =>
            prev && prev.id === sid ? { ...prev, title: evt.title || prev.title } : prev
          );
          break;
        }
        default:
          break;
      }
    };

    const channel = new Channel<ServerEvent>();
    channel.onmessage = handleEvent;

    invoke('subscribe_events', { channel }).catch((e: unknown) => {
      console.error('Gagal subscribe event:', e);
    });

    return () => {
      cancelled = true;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Ref supaya callback event selalu punya sesi terbaru
  const selectedSessionRef = useRef<Session | null>(null);
  useEffect(() => {
    selectedSessionRef.current = selectedSession;
  }, [selectedSession]);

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

  const loadModels = async () => {
    try {
      const result = await invoke<ModelOption[]>('get_models');
      setModels(result || []);
    } catch (e) {
      console.error('Gagal memuat model:', e);
    }
  };

  const loadMessagesRef = useRef<((sessionId: string) => Promise<void>) | null>(null);

  const loadMessages = async (sessionId: string) => {
    // JANGAN set loadingMessages saat reload di background (mencegah UI berkedip)
    setError('');
    try {
      const result = await invoke<ChatMessage[]>('get_messages', { sessionId });
      setMessages(result || []);
      // Kalau pesan terakhir assistant sudah finished, matikan status processing
      const lastMsg = result[result.length - 1];
      if (lastMsg && lastMsg.role === 'assistant' && lastMsg.finished) {
        setProcessing(false);
        // Bersihkan streaming & activity kalau pesan sudah final
        streamingRef.current = '';
        setStreamingText('');
        activityRef.current = null;
        setActivity(null);
      } else if (!processingRef.current) {
        streamingRef.current = '';
        setStreamingText('');
        activityRef.current = null;
        setActivity(null);
      }
    } catch (e) {
      setError(`Gagal memuat pesan: ${String(e)}`);
      setMessages([]);
    }
  };
  loadMessagesRef.current = loadMessages;

  const selectSession = (session: Session) => {
    setSelectedSession(session);
    setProcessing(false);
    loadMessages(session.id);
  };

  const handleSendPrompt = async () => {
    if (!selectedSession || !inputText.trim()) return;

    const text = inputText;
    setError('');
    try {
      await invoke('send_prompt', {
        sessionId: selectedSession.id,
        text,
      });
      setStatus('Pesan terkirim');
      setInputText('');
      setProcessing(true);
      // Refresh pesan agar pesan user langsung muncul
      loadMessages(selectedSession.id);
    } catch (e) {
      setError(`Gagal kirim pesan: ${String(e)}`);
    }
  };

  const handleInterrupt = async () => {
    if (!selectedSession) return;
    setError('');
    try {
      await invoke('interrupt_session', { sessionId: selectedSession.id });
      setStatus('Proses dihentikan');
      setProcessing(false);
      streamingRef.current = '';
      setStreamingText('');
      activityRef.current = null;
      setActivity(null);
      loadMessages(selectedSession.id);
    } catch (e) {
      setError(`Gagal stop: ${String(e)}`);
    }
  };

  const handleFork = async () => {
    if (!selectedSession) return;
    setError('');
    try {
      const newId = await invoke<string>('fork_session', { sessionId: selectedSession.id });
      setStatus(`Sesi di-fork: ${newId}`);
      await loadSessions();
    } catch (e) {
      setError(`Gagal fork: ${String(e)}`);
    }
  };

  const handleRevert = async () => {
    if (!selectedSession) return;
    setError('');
    try {
      const restoredText = await invoke<string>('revert_session', { sessionId: selectedSession.id });
      setStatus('Pesan terakhir di-undo (revert) - teks dikembalikan ke input');
      // Kembalikan teks pesan yang di-revert ke kolom input supaya bisa diedit/dikirim ulang
      setInputText(restoredText || '');
      loadMessages(selectedSession.id);
    } catch (e) {
      setError(`Gagal undo: ${String(e)}`);
    }
  };

  const handleModelChange = async (e: React.ChangeEvent<HTMLSelectElement>) => {
    const value = e.target.value;
    setSelectedModel(value);
    if (!selectedSession || !value) return;

    const model = models.find((m) => `${m.provider_id}/${m.id}` === value);
    if (!model) return;

    setError('');
    try {
      await invoke('set_session_model', {
        sessionId: selectedSession.id,
        modelId: model.id,
        providerId: model.provider_id,
      });
      setStatus(`Model diganti ke ${model.name}`);
    } catch (err) {
      setError(`Gagal ganti model: ${String(err)}`);
    }
  };

  return (
    <div className="layout">
      {/* Sidebar */}
      <div className="sidebar">
        <div className="sidebar-header">
          <h1>Sessions</h1>
          <button className="btn-refresh" onClick={loadSessions} title="Muat ulang daftar sesi">
            ⟳ Refresh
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
                  onClick={() => selectSession(session)}
                  title={session.title}
                >
                  {session.title}
                </button>
              </li>
            ))
          )}
        </ul>
      </div>

      {/* Main area */}
      <div className="chat-area">
        <div className="chat-header">
          <h2>{selectedSession ? selectedSession.title : 'Pilih sesi dari sidebar'}</h2>
          {selectedSession && (
            <div className="chat-toolbar">
              <button
                className={`btn-action autoscroll-toggle ${autoScroll ? 'on' : 'off'}`}
                onClick={() => setAutoScroll((a) => !a)}
                title={
                  autoScroll
                    ? 'Autoscroll aktif - klik untuk matikan'
                    : 'Autoscroll mati - klik untuk aktifkan'
                }
              >
                {autoScroll ? '⬇ Autoscroll ON' : '⬇ Autoscroll OFF'}
              </button>
              <select
                className="model-select"
                value={selectedModel}
                onChange={handleModelChange}
                title="Pilih model"
              >
                <option value="">-- model --</option>
                {models.map((m) => (
                  <option key={`${m.provider_id}/${m.id}`} value={`${m.provider_id}/${m.id}`}>
                    {m.name}
                  </option>
                ))}
              </select>
              {processing ? (
                <button className="btn-action stop" onClick={handleInterrupt}>
                  ⏹ Stop
                </button>
              ) : (
                <>
                  <button className="btn-action" onClick={handleFork} title="Fork sesi ini">
                    Fork
                  </button>
                  <button className="btn-action danger" onClick={handleRevert} title="Undo perubahan terakhir">
                    Undo
                  </button>
                </>
              )}
            </div>
          )}
        </div>

        {error && <div className="status-bar">{error}</div>}
        {!error && status && (
          <div className={`status-bar ${processing ? 'busy' : 'ok'}`}>{status}</div>
        )}

        <div className="chat-body" ref={scrollRef}>
          {loadingMessages ? (
            <p>Memuat pesan...</p>
          ) : messages.length === 0 && !streamingText && !activity ? (
            <p>
              {selectedSession
                ? 'Belum ada pesan di sesi ini'
                : 'Konten chat akan muncul di sini'}
            </p>
          ) : (
            <>
              {messages.map((msg) => (
                <div key={msg.id} className={`chat-msg ${msg.role}`}>
                  <div className="chat-msg-role">
                    {msg.role === 'user' ? 'Kamu' : 'Assistant'}
                    <span className="chat-msg-time">{formatTime(msg.created)}</span>
                  </div>
                  {msg.parts.map((part, i) => {
                    if (part.kind === 'reasoning') {
                      return (
                        <div key={i} className="chat-part chat-part-reasoning">
                          <CollapsiblePart title="💭 Thought">
                            <div className="chat-part-body">
                              <ReactMarkdown remarkPlugins={[remarkGfm]}>{part.text}</ReactMarkdown>
                            </div>
                          </CollapsiblePart>
                        </div>
                      );
                    }
                    if (part.kind === 'tool') {
                      return (
                        <div key={i} className="chat-part chat-part-tool">
                          <CollapsiblePart
                            title={`🔧 ${part.tool_name || part.text}`}
                            defaultOpen={!!part.tool_output}
                          >
                            {part.tool_input && (
                              <pre className="chat-part-body chat-part-tool-input">{part.tool_input}</pre>
                            )}
                            {part.tool_output && (
                              <div className="chat-part-tool-output">
                                <div className="chat-part-sublabel">Output</div>
                                <pre className="chat-part-tool-output-text">{part.tool_output}</pre>
                              </div>
                            )}
                          </CollapsiblePart>
                        </div>
                      );
                    }
                    return (
                      <div key={i} className="chat-part chat-part-text">
                        <ReactMarkdown remarkPlugins={[remarkGfm]}>{part.text}</ReactMarkdown>
                      </div>
                    );
                  })}
                </div>
              ))}

              {/* Aktivitas realtime: thinking / tool dipanggil */}
              {activity && (
                <CollapsibleActivity activity={activity} scrollRef={activityScrollRef} />
              )}

              {/* Streaming bubble: teks assistant yang sedang diketik */}
              {streamingText && (
                <div className="chat-msg assistant streaming">
                  <div className="chat-msg-role">
                    Assistant
                    <span className="chat-msg-time">sedang menulis...</span>
                  </div>
                  <div className="chat-part chat-part-text">
                    <ReactMarkdown remarkPlugins={[remarkGfm]}>{streamingText}</ReactMarkdown>
                  </div>
                </div>
              )}

              {processing && !streamingText && !activity && (
                <div className="processing-indicator">Sesi sedang memproses...</div>
              )}
            </>
          )}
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
