import { useEffect, useMemo, useRef, useState } from "react";
import { Circle, FileDown, FolderOpen, GitCompare, Save, Square, Trash2, Waves } from "lucide-react";
import { useStore } from "../lib/store";
import { openTextFile, saveTextFile } from "../lib/api";
import { fmtEng } from "../lib/format";
import type { ScopeCompare, ScopeData, ScopeMark, ScopeSample, TriggerKind } from "../lib/types";
import { Plot, type Series, type VMarker } from "../components/Plot";
import { Badge, Button, Card, Hint, NumField, PageHeader, Segmented, Select, Toggle } from "../components/ui";

type Key = "code" | "rwb" | "vw" | "meter_vw" | "frame_us";
const CHANNELS: { key: Key; label: string; unit: string; color: string }[] = [
  { key: "code", label: "Код N", unit: "", color: "var(--accent)" },
  { key: "rwb", label: "R_WB (модель)", unit: "Ω", color: "var(--sig)" },
  { key: "vw", label: "V_W (модель)", unit: "V", color: "var(--clk)" },
  { key: "meter_vw", label: "V_W (мультиметр симулятора)", unit: "V", color: "var(--pwr)" },
  { key: "frame_us", label: "Время кадра (ПК)", unit: "µs", color: "var(--warn)" },
];
const TRIGGERS: { id: TriggerKind | "none"; label: string; needs: boolean }[] = [
  { id: "none", label: "Без триггера", needs: false },
  { id: "error", label: "Ошибка связи или отказ", needs: false },
  { id: "mismatch", label: "Расхождение при сверке", needs: false },
  { id: "frame_us_above", label: "Время кадра выше, мкс", needs: true },
  { id: "code_above", label: "Код выше", needs: true },
  { id: "code_below", label: "Код ниже", needs: true },
];
type Which = "live" | "A" | "B";

const val = (s: ScopeSample, k: Key) => (s[k] as number | null) ?? NaN;
const sec = (ms: number) => `${(ms / 1000).toFixed(ms < 10000 ? 2 : 1)} с`;

export function ScopeView() {
  const snap = useStore((s) => s.snap)!;
  const status = useStore((s) => s.status?.scope) ?? snap.scope;
  const call = useStore((s) => s.call);
  const toast = useStore((s) => s.toast);
  const [data, setData] = useState<Record<Which, ScopeData | null>>({ live: null, A: null, B: null });
  const [show, setShow] = useState<Which | "AB">("live");
  const [keys, setKeys] = useState<Key[]>(["code", "vw"]);
  const [interval, setIntervalMs] = useState(350);
  const [trig, setTrig] = useState<TriggerKind | "none">("none");
  const [trigVal, setTrigVal] = useState(200);
  const [trigStop, setTrigStop] = useState(true);
  const [cur, setCur] = useState<[number, number]>([0, 100]);
  const [cmp, setCmp] = useState<ScopeCompare | null>(null);
  const rev = useRef(-1);

  // pull new live samples when the recorder changed; slots on demand
  useEffect(() => {
    if (status.rev === rev.current) return;
    rev.current = status.rev;
    void (async () => {
      const live = await call<ScopeData>("scope_get", { which: "live" }, true);
      const a = status.slots[0] ? await call<ScopeData>("scope_get", { which: "A" }, true) : null;
      const b = status.slots[1] ? await call<ScopeData>("scope_get", { which: "B" }, true) : null;
      setData({ live, A: a, B: b });
      if (status.slots[0] || status.slots[1]) setCmp(await call<ScopeCompare>("scope_compare", {}, true));
      else setCmp(null);
    })();
  }, [status.rev, status.slots, call]);

  // the shown sessions and the cursor interval in ms
  // a slot may have been cleared: fall back to the recording, keep the choice
  const missing = (show === "A" && !status.slots[0]) || (show === "B" && !status.slots[1]) || (show === "AB" && !(status.slots[0] && status.slots[1]));
  const eff = missing ? "live" : show;
  const shown: [string, ScopeData | null, string][] =
    eff === "AB" ? [["A", data.A, ""], ["B", data.B, "5 4"]] : [[eff === "live" ? "Запись" : eff, data[eff], ""]];
  const dur = Math.max(1, ...shown.map(([, d]) => d?.samples.at(-1)?.t_ms ?? 0));
  const from = (cur[0] / 100) * dur;
  const to = (cur[1] / 100) * dur;

  const plots = useMemo(
    () =>
      keys.map((k) => {
        const ch = CHANNELS.find((c) => c.key === k)!;
        const series: Series[] = shown
          .filter(([, d]) => d && d.samples.length)
          .map(([name, d, dash]) => ({
            name: `${name}: ${ch.label}`,
            x: d!.samples.map((s) => s.t_ms / 1000),
            y: d!.samples.map((s) => val(s, k)),
            color: dash ? "var(--fg2)" : ch.color,
            dash: dash || undefined,
            width: 1.8,
          }));
        return { ch, series };
      }),
    [keys, shown]
  );

  const marks: VMarker[] = useMemo(() => {
    const d = shown[0][1];
    if (!d) return [];
    const color = (m: ScopeMark) => (m.kind === "error" ? "var(--err)" : m.kind === "trigger" ? "var(--warn)" : "var(--line-2)");
    const imp = d.marks.filter((m) => m.kind === "error" || m.kind === "trigger");
    const writes = d.marks.filter((m) => m.kind === "write").slice(-40);
    return [...writes, ...imp].map((m) => ({ x: m.t_ms / 1000, color: color(m), dash: m.kind === "write", label: m.kind === "trigger" ? "триггер" : undefined }));
  }, [shown]);
  const cursors: VMarker[] = [
    { x: from / 1000, color: "var(--accent)", label: "1" },
    { x: to / 1000, color: "var(--accent)", label: "2" },
  ];

  const at = (t: number) => {
    const d = shown[0][1];
    if (!d || !d.samples.length) return null;
    return d.samples.reduce((b, s) => (Math.abs(s.t_ms - t) < Math.abs(b.t_ms - t) ? s : b));
  };
  const c1 = at(from),
    c2 = at(to);

  const start = async () => {
    const trigger = trig === "none" ? null : { kind: trig, value: trigVal, stop: trigStop };
    setShow("live");
    setCur([0, 100]);
    await call("scope_start", { interval_ms: interval, trigger, name: `Запись ${new Date().toLocaleTimeString("ru-RU")}` });
  };
  const exportCsv = async () => {
    const which = eff === "AB" ? "A" : eff;
    const r = await call<{ text: string; name: string }>("scope_export", { which, format: "csv", from_ms: from, to_ms: to });
    if (r && (await saveTextFile("digipot_scope.csv", r.text, { name: "CSV", extensions: ["csv"] }))) toast("ok", "CSV интервала сохранён");
  };
  const saveSession = async () => {
    const which = eff === "AB" ? "A" : eff;
    const r = await call<{ text: string }>("scope_export", { which, format: "jsonl" });
    if (r && (await saveTextFile("digipot_session.jsonl", r.text, { name: "Сеанс DigiPot", extensions: ["jsonl"] }))) toast("ok", "Сеанс сохранён");
  };
  const load = async (slot: "A" | "B") => {
    const text = await openTextFile({ name: "Сеанс DigiPot", extensions: ["jsonl", "json", "txt"] });
    if (text != null && (await call("scope_load", { slot, text }))) toast("ok", `Сеанс загружен в ${slot}`);
  };

  const tr = TRIGGERS.find((t) => t.id === trig)!;
  const fmtCh = (k: string, v: number | null | undefined) => {
    if (v == null || !isFinite(v)) return "—";
    const ch = CHANNELS.find((c) => c.key === k);
    if (k === "code") return v.toFixed(1);
    if (k === "frame_us") return `${v.toFixed(0)} мкс`;
    return fmtEng(v, ch?.unit ?? "", 4);
  };

  return (
    <div className="max-w-[1500px]">
      <PageHeader
        icon={<Waves size={20} />}
        title="Осциллограф"
        subtitle="Запись сеанса по времени: код, R_WB, V_W, время обмена и события шины. Запись и воспроизведение ничего не посылают плате."
        actions={
          status.on ? (
            <Button variant="danger" icon={<Square size={13} />} onClick={() => call("scope_stop")}>
              Стоп
            </Button>
          ) : (
            <Button variant="primary" icon={<Circle size={13} />} onClick={start}>
              Запись
            </Button>
          )
        }
      />

      <div className="grid gap-4 xl:grid-cols-[minmax(0,1fr)_360px]">
        <div className="space-y-4 min-w-0">
          <Card
            title={status.on ? "Идёт запись" : "Сеанс"}
            subtitle={`${status.n} замеров · ${sec(status.duration_ms)}${status.trigger ? ` · триггер: ${status.trigger}` : ""}${status.fired_ms != null ? ` · сработал на ${sec(status.fired_ms)}` : ""}`}
            actions={
              <Segmented
                value={eff}
                onChange={(v) => setShow(v)}
                options={[
                  { value: "live", label: "Запись" },
                  ...(status.slots[0] ? [{ value: "A" as const, label: "A" }] : []),
                  ...(status.slots[1] ? [{ value: "B" as const, label: "B" }] : []),
                  ...(status.slots[0] && status.slots[1] ? [{ value: "AB" as const, label: "A + B" }] : []),
                ]}
              />
            }
          >
            <div className="flex flex-wrap gap-1.5 mb-3">
              {CHANNELS.map((c) => (
                <Button
                  key={c.key}
                  size="sm"
                  variant={keys.includes(c.key) ? "outline" : "ghost"}
                  active={keys.includes(c.key)}
                  onClick={() => setKeys(keys.includes(c.key) ? keys.filter((k) => k !== c.key) : [...keys, c.key])}
                >
                  <span className="inline-block h-2 w-2 rounded-full mr-1" style={{ background: c.color }} />
                  {c.label}
                </Button>
              ))}
            </div>
            {shown.every(([, d]) => !d || !d.samples.length) ? (
              <Hint>Нажмите «Запись», затем меняйте код на «Потенциометре» или условия на плате — здесь появятся графики. Отметки: пунктир — запись на шину, красная — ошибка, жёлтая — триггер.</Hint>
            ) : (
              <div className="space-y-3">
                {plots.map(({ ch, series }) => (
                  <div key={ch.key}>
                    <div className="text-[11.5px] text-muted mb-0.5">
                      {ch.label}
                      {ch.unit && `, ${ch.unit}`}
                    </div>
                    <Plot series={series} height={150} vMarkers={[...marks, ...cursors]} shade={[from / 1000, to / 1000]} xFmt={(v) => `${v.toFixed(1)} с`} tooltipX={(v) => `${v.toFixed(2)} с`} legend={eff === "AB"} />
                  </div>
                ))}
              </div>
            )}
            <div className="mt-3 grid gap-2 sm:grid-cols-2">
              <label className="text-[11.5px] text-muted">
                Курсор 1: <span className="num text-fg">{sec(from)}</span>
                <input type="range" min={0} max={100} step={0.1} value={cur[0]} onChange={(e) => setCur([Math.min(+e.target.value, cur[1]), cur[1]])} className="w-full" />
              </label>
              <label className="text-[11.5px] text-muted">
                Курсор 2: <span className="num text-fg">{sec(to)}</span>
                <input type="range" min={0} max={100} step={0.1} value={cur[1]} onChange={(e) => setCur([cur[0], Math.max(+e.target.value, cur[0])])} className="w-full" />
              </label>
            </div>
            {c1 && c2 && (
              <div className="mt-2 overflow-x-auto">
                <table className="w-full text-[11.5px] num">
                  <thead className="text-muted">
                    <tr>
                      <th className="text-left font-normal py-1">Канал</th>
                      <th className="text-right font-normal">Курсор 1</th>
                      <th className="text-right font-normal">Курсор 2</th>
                      <th className="text-right font-normal">Разница</th>
                    </tr>
                  </thead>
                  <tbody>
                    {CHANNELS.map((c) => (
                      <tr key={c.key} className="border-t border-line">
                        <td className="py-1">{c.label}</td>
                        <td className="text-right">{fmtCh(c.key, val(c1, c.key))}</td>
                        <td className="text-right">{fmtCh(c.key, val(c2, c.key))}</td>
                        <td className="text-right">{fmtCh(c.key, val(c2, c.key) - val(c1, c.key))}</td>
                      </tr>
                    ))}
                    <tr className="border-t border-line">
                      <td className="py-1">Время</td>
                      <td className="text-right">{sec(c1.t_ms)}</td>
                      <td className="text-right">{sec(c2.t_ms)}</td>
                      <td className="text-right">{sec(c2.t_ms - c1.t_ms)}</td>
                    </tr>
                  </tbody>
                </table>
              </div>
            )}
          </Card>

          {cmp && (cmp.a || cmp.b) && (
            <Card title="Сравнение A / B" icon={<GitCompare size={15} />} subtitle="Время отсчитывается от первого замера каждого сеанса">
              <div className="overflow-x-auto">
                <table className="w-full text-[11.5px] num">
                  <thead className="text-muted">
                    <tr>
                      <th className="text-left font-normal py-1">Показатель</th>
                      <th className="text-right font-normal">A {cmp.a?.name}</th>
                      <th className="text-right font-normal">B {cmp.b?.name}</th>
                      <th className="text-right font-normal">B − A</th>
                    </tr>
                  </thead>
                  <tbody>
                    {[
                      ["Источник", cmp.a?.source, cmp.b?.source, ""],
                      ["Замеров", cmp.a?.n, cmp.b?.n, ""],
                      ["Длительность", cmp.a ? sec(cmp.a.duration_ms) : "—", cmp.b ? sec(cmp.b.duration_ms) : "—", ""],
                      ["Частота наблюдения", cmp.a?.rate_hz?.toFixed(2) ?? "—", cmp.b?.rate_hz?.toFixed(2) ?? "—", "Гц"],
                      ["Пропуски", cmp.a?.gaps, cmp.b?.gaps, ""],
                      ["Ошибки", cmp.a?.errors, cmp.b?.errors, ""],
                    ].map(([l, a, b, u]) => (
                      <tr key={String(l)} className="border-t border-line">
                        <td className="py-1">{l}</td>
                        <td className="text-right">{a ?? "—"}</td>
                        <td className="text-right">{b ?? "—"}</td>
                        <td className="text-right text-muted">{u}</td>
                      </tr>
                    ))}
                    {(cmp.a ?? cmp.b)!.channels.map((c, i) => (
                      <tr key={c.key} className="border-t border-line">
                        <td className="py-1">{c.label}, среднее</td>
                        <td className="text-right">{fmtCh(c.key, cmp.a?.channels[i].mean)}</td>
                        <td className="text-right">{fmtCh(c.key, cmp.b?.channels[i].mean)}</td>
                        <td className="text-right">{fmtCh(c.key, cmp.delta.find(([k]) => k === c.key)?.[1])}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </Card>
          )}
        </div>

        <div className="space-y-4">
          <Card title="Настройки записи">
            <div className="space-y-2.5 text-[12.5px]">
              <div className="flex items-center gap-2">
                <span className="w-32 text-fg2">Интервал, мс</span>
                <NumField value={interval} min={50} max={60000} step={50} onCommit={(v) => setIntervalMs(v)} />
              </div>
              <div className="flex items-center gap-2">
                <span className="w-32 text-fg2">Триггер</span>
                <Select className="flex-1" value={trig} onChange={(v) => setTrig(v)} options={TRIGGERS.map((t) => ({ value: t.id, label: t.label }))} />
              </div>
              {tr.needs && (
                <div className="flex items-center gap-2">
                  <span className="w-32 text-fg2">Порог</span>
                  <NumField value={trigVal} min={0} max={1e7} step={1} onCommit={(v) => setTrigVal(v)} />
                </div>
              )}
              {trig !== "none" && (
                <div className="flex items-center gap-2">
                  <span className="w-32 text-fg2">Остановить при срабатывании</span>
                  <Toggle checked={trigStop} onChange={setTrigStop} />
                </div>
              )}
              <Hint>
                Замер берётся при каждом опросе движка, не чаще заданного интервала. Интерфейс опрашивает его раз в 350 мс, поэтому фактическая частота показана в сравнении. Значения R_WB и V_W — расчёт модели по записанному коду; мультиметр есть только у симулятора.
              </Hint>
            </div>
          </Card>

          <Card title="Сеансы">
            <div className="grid grid-cols-2 gap-2">
              <Button size="sm" icon={<FileDown size={13} />} onClick={exportCsv} disabled={!shown[0][1]?.samples.length}>
                CSV интервала
              </Button>
              <Button size="sm" icon={<Save size={13} />} onClick={saveSession} disabled={!shown[0][1]?.samples.length}>
                Сохранить сеанс
              </Button>
              <Button size="sm" onClick={() => call("scope_keep", { slot: "A" })} disabled={!status.n}>
                Запись → A
              </Button>
              <Button size="sm" onClick={() => call("scope_keep", { slot: "B" })} disabled={!status.n}>
                Запись → B
              </Button>
              <Button size="sm" icon={<FolderOpen size={13} />} onClick={() => load("A")}>
                Открыть в A
              </Button>
              <Button size="sm" icon={<FolderOpen size={13} />} onClick={() => load("B")}>
                Открыть в B
              </Button>
            </div>
            <div className="mt-3 space-y-1.5 text-[12px]">
              {(["A", "B"] as const).map((slot, i) => (
                <div key={slot} className="flex items-center gap-2">
                  <Badge tone={status.slots[i] ? "accent" : "muted"}>{slot}</Badge>
                  <span className="truncate flex-1">{status.slots[i] ? `${status.slots[i]![0]} · ${status.slots[i]![1]} замеров` : "пусто"}</span>
                  {status.slots[i] && <Button size="sm" variant="ghost" icon={<Trash2 size={12} />} title={`Очистить ${slot}`} onClick={() => call("scope_clear", { slot })} />}
                </div>
              ))}
            </div>
            <div className="mt-3">
              <Hint tone="ok">Воспроизведение и сравнение работают только с сохранёнными данными: плата не получает команд, что бы ни было в файле сеанса.</Hint>
            </div>
          </Card>
        </div>
      </div>
    </div>
  );
}
