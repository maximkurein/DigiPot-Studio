import { useState } from "react";
import { Activity, Bot, Send, ClipboardCopy, FlaskConical, Gauge, RefreshCw, RotateCcw, Timer } from "lucide-react";
import { useStore } from "../lib/store";
import { aiAsk, copyText } from "../lib/api";
import type { SelfTest } from "../lib/types";
import { Badge, Button, Card, Hint, Led, PageHeader, Stat } from "../components/ui";

/** `bridge_timing`: frame time on the bridge (BRIDGE 2) vs. the whole call on the PC. */
interface BridgeTiming {
  supported: boolean;
  reason?: string;
  n?: number;
  errors?: number;
  pc_us_mean?: number | null;
  pc_us_max?: number | null;
  bridge_us_mean?: number | null;
  bridge_us_max?: number | null;
  rest_us_mean?: number | null;
}

/** Microseconds → "123 мкс" / "1.23 мс"; null → "—". */
const fmtUs = (v: number | null) => (v == null ? "—" : v >= 1000 ? `${(v / 1000).toFixed(2)} мс` : `${v.toFixed(0)} мкс`);

export function DiagView() {
  const snap = useStore((s) => s.snap)!;
  const call = useStore((s) => s.call);
  const toast = useStore((s) => s.toast);
  const [test, setTest] = useState<SelfTest | null>(null);
  const [running, setRunning] = useState(false);
  const [report, setReport] = useState("");
  const [aiUrl, setAiUrl] = useState(() => localStorage.getItem("digipot.ai.url") ?? "http://127.0.0.1:11434");
  const [aiModel, setAiModel] = useState(() => localStorage.getItem("digipot.ai.model") ?? "llama3.2");
  const [answer, setAnswer] = useState("");
  const [asking, setAsking] = useState(false);

  const ask = async () => {
    localStorage.setItem("digipot.ai.url", aiUrl);
    localStorage.setItem("digipot.ai.model", aiModel);
    setAsking(true);
    setAnswer("");
    try {
      setAnswer(await aiAsk(aiUrl, aiModel, report));
    } catch (e) {
      toast("err", String(e).replace(/^Error:\s*/, ""));
    }
    setAsking(false);
  };
  const k = snap.stats;
  const onSim = snap.link.kind === "sim";

  const runTest = async () => {
    setRunning(true);
    const r = await call<SelfTest>("selftest");
    setRunning(false);
    if (r) {
      setTest(r);
      toast(r.passed === r.checks.length ? "ok" : "err", `Самопроверка: ${r.passed} из ${r.checks.length}`);
    }
  };

  const [timing, setTiming] = useState<BridgeTiming | null>(null);
  const measureBridge = async () => setTiming(await call<BridgeTiming>("bridge_timing", { n: 50 }));

  const collect = async () => {
    const r = await call<{ text: string }>("diag_report", { log: 30 });
    if (r) setReport(r.text);
  };

  const copy = async () => {
    const ok = await copyText(report);
    toast(ok ? "ok" : "err", ok ? "Снимок скопирован — вставьте его в чат ИИ" : "Буфер обмена недоступен");
  };

  return (
    <div className="max-w-[1400px]">
      <PageHeader
        icon={<Activity size={20} />}
        title="Диагностика"
        subtitle="Самопроверка модели на отдельном виртуальном кристалле, статистика обмена и снимок состояния для ИИ-помощника."
      />
      <div className="grid gap-4 lg:grid-cols-2">
        <Card
          title="Самопроверка"
          icon={<FlaskConical size={15} />}
          subtitle="Свой виртуальный MCP4161 — к плате ничего не уходит"
          actions={
            <Button size="sm" variant="primary" icon={<RefreshCw size={13} className={running ? "spin" : undefined} />} onClick={runTest} disabled={running}>
              Запустить
            </Button>
          }
        >
          {test ? (
            <div className="space-y-1.5">
              <div className="flex items-center gap-2 text-[12.5px]">
                <Badge tone={test.passed === test.checks.length ? "ok" : "err"}>
                  {test.passed} из {test.checks.length}
                </Badge>
                <span className="text-muted">
                  {test.total_ms.toFixed(1)} мс на ПК · версия {test.version} · источник: виртуальный кристалл
                </span>
              </div>
              {test.checks.map((c) => (
                <div key={c.name} className="flex items-start gap-2.5 rounded-lg border border-line bg-panel2 px-3 py-2">
                  <span className="pt-1">
                    <Led tone={c.ok ? "ok" : "err"} size={8} />
                  </span>
                  <div className="min-w-0 flex-1">
                    <div className="text-[12.5px] font-medium">{c.name}</div>
                    <div className="text-[11.5px] text-muted">{c.detail}</div>
                  </div>
                  <span className="text-[11px] text-muted num">{c.ms.toFixed(1)} мс</span>
                </div>
              ))}
            </div>
          ) : (
            <Hint>
              Девять сценариев: включение питания, запись и чтение движка, пределы инкремента, сверка всех регистров, неверная команда и восстановление связи, оборванный кадр, конфликт на линии SDI/SDO, EEPROM во время записи (EEWA) и цикл питания. Проверка
              идёт через тот же движок, что и экраны, но на собственном симуляторе — подключённая плата не получает ни одного кадра, ресурс EEPROM не расходуется.
            </Hint>
          )}
        </Card>

        <Card
          title="Обмен с активным подключением"
          icon={<Gauge size={15} />}
          subtitle={`${onSim ? "Симулятор" : snap.link.name} · с момента подключения`}
          actions={
            <>
              <Button size="sm" variant="ghost" icon={<Timer size={13} />} title="50 чтений STATUS; мост (BRIDGE 2) сообщает длительность кадра от CS↓ до CS↑" onClick={measureBridge}>
                Время на мосте
              </Button>
              <Button size="sm" variant="ghost" icon={<RotateCcw size={13} />} title="Сбросить статистику" onClick={() => call("reset_stats")} />
            </>
          }
        >
          <div className="grid grid-cols-3 gap-2">
            <Stat label="Кадров" value={k.frames} />
            <Stat label="Ошибок связи" value={k.link_errors} tone={k.link_errors ? "err" : undefined} />
            <Stat label="CMDERR (сим.)" value={onSim ? k.sim_errors : "—"} tone={k.sim_errors ? "warn" : undefined} />
            <Stat label="Последний кадр" value={fmtUs(k.last_us)} />
            <Stat label="Среднее" value={fmtUs(k.mean_us)} sub={`мин ${fmtUs(k.min_us)}`} />
            <Stat label="Максимум" value={fmtUs(k.max_us)} />
          </div>
          {timing && (
            <div className="mt-3">
              {timing.supported ? (
                <div className="grid grid-cols-2 gap-2">
                  <Stat label="Кадр на мосте" value={fmtUs(timing.bridge_us_mean ?? null)} sub={`макс ${fmtUs(timing.bridge_us_max ?? null)}`} />
                  <Stat label="Вызов на ПК" value={fmtUs(timing.pc_us_mean ?? null)} sub={`макс ${fmtUs(timing.pc_us_max ?? null)}`} />
                  <Stat label="USB, драйвер и ПК" value={fmtUs(timing.rest_us_mean ?? null)} />
                  <Stat label="Чтений / ошибок" value={`${timing.n} / ${timing.errors}`} tone={timing.errors ? "err" : undefined} />
                </div>
              ) : (
                <Hint tone="warn">{timing.reason}</Hint>
              )}
            </div>
          )}
          <div className="mt-3">
            <Hint>
              Время измерено на этом компьютере вокруг одного вызова подключения. Для USB-моста в него входят драйвер порта, USB и прошивка моста, а не только кадр SPI — это не замер на кристалле. Отказы CMDERR видит только симулятор: настоящий MCP4161 молча
              игнорирует неверную команду, на плате их выдаёт сверка чтением.
            </Hint>
          </div>
        </Card>

        <Card
          className="lg:col-span-2"
          title="Снимок для ИИ-помощника"
          icon={<Bot size={15} />}
          subtitle="Версия, источник данных, регистры, расчёт, обмен и хвост журнала шины"
          actions={
            <>
              <Button size="sm" onClick={collect}>
                Собрать снимок
              </Button>
              <Button size="sm" variant="primary" icon={<ClipboardCopy size={13} />} onClick={copy} disabled={!report}>
                Копировать
              </Button>
            </>
          }
        >
          <textarea
            className="w-full h-[340px] rounded-lg border border-line bg-panel2 p-3 text-[11.5px] num leading-relaxed outline-none focus:ring-1 focus:ring-accent resize-y"
            spellCheck={false}
            value={report}
            placeholder="Нажмите «Собрать снимок», допишите вопрос внизу и скопируйте текст в Cursor, Codex или Claude."
            onChange={(e) => setReport(e.target.value)}
          />
          <div className="mt-3 rounded-lg border border-line bg-panel2 p-3">
            <div className="flex flex-wrap items-center gap-2 text-[12px]">
              <span className="text-fg2 font-medium">Локальная модель (Ollama)</span>
              <input className="h-7 w-[210px] rounded-md border border-line bg-panel px-2 num outline-none" value={aiUrl} onChange={(e) => setAiUrl(e.target.value)} title="Только этот компьютер: 127.0.0.1, localhost, ::1" />
              <input className="h-7 w-[140px] rounded-md border border-line bg-panel px-2 num outline-none" value={aiModel} onChange={(e) => setAiModel(e.target.value)} title="Имя модели в Ollama" />
              <Button size="sm" icon={<Send size={12} className={asking ? "spin" : undefined} />} onClick={ask} disabled={!report || asking}>
                {asking ? "Ждём ответ…" : "Спросить"}
              </Button>
            </div>
            {answer && <pre className="mt-2 whitespace-pre-wrap text-[12px] leading-relaxed text-fg2 max-h-[300px] overflow-auto scroll-thin">{answer}</pre>}
            <div className="mt-1.5 text-[11px] text-muted">Запрос уходит только по кнопке и только на этот компьютер. Ключей нет, ответ — просто текст: приложение его не выполняет.</div>
          </div>
          <div className="mt-2">
            <Hint tone="warn">
              Приложение никуда не отправляет снимок само и не выполняет ответы модели. Прежде чем применить совет на плате, проверьте его на симуляторе. Запись EEPROM остаётся ручной: каждое подтверждение тратит один из ~1 млн циклов.
            </Hint>
          </div>
        </Card>
      </div>
    </div>
  );
}
