import { useEffect, useState } from "react";
import { FlaskConical, GitCompare, History, Lightbulb, Play, RefreshCw, Trash2, Wrench } from "lucide-react";
import { useStore } from "../lib/store";
import { fmtEng } from "../lib/format";
import type { Advice, Measurement, TryResult } from "../lib/types";
import { Badge, Button, Card, Hint, NumField, PageHeader } from "../components/ui";

const pct = (v: number | null) => (v == null ? "—" : `${v >= 0 ? "+" : ""}${v.toFixed(2)} %`);
const us = (v: number | null) => (v == null ? "—" : `${v.toFixed(0)} мкс`);
const when = (t: number) => new Date(t * 1000).toLocaleString("ru-RU", { day: "2-digit", month: "2-digit", hour: "2-digit", minute: "2-digit", second: "2-digit" });
const num = (v: number) => (Math.abs(v) >= 100 ? v.toFixed(0) : Math.abs(v) >= 1 ? v.toFixed(2) : v.toPrecision(3));

function AdviceCard({ a, onTry, onApply, busy }: { a: Advice; onTry: () => void; onApply: () => void; busy: boolean }) {
  const [armed, setArmed] = useState(false);
  const rows: [string, string][] = [
    ["Основание", a.basis],
    ["Риск", a.risk],
    ["Ожидаемый эффект", a.effect],
    ["Проверка", a.check],
    ["Откат", a.rollback],
  ];
  return (
    <div className="rounded-xl border border-line bg-panel2 p-3">
      <div className="flex items-center gap-2 mb-1.5">
        <span className="text-[13px] font-semibold flex-1">{a.title}</span>
        {a.patch ? <Badge tone="accent">модель</Badge> : <Badge tone="warn">ручной шаг на стенде</Badge>}
      </div>
      <dl className="grid grid-cols-[130px_1fr] gap-x-3 gap-y-1 text-[11.5px]">
        {rows.map(([k, v]) => (
          <div key={k} className="contents">
            <dt className="text-muted">{k}</dt>
            <dd>{v}</dd>
          </div>
        ))}
        {a.patch && (
          <div className="contents">
            <dt className="text-muted">Изменение</dt>
            <dd className="num">
              {Object.entries(a.patch)
                .map(([k, v]) => `${k} = ${num(v)}`)
                .join(", ")}
            </dd>
          </div>
        )}
      </dl>
      {a.patch && (
        <div className="flex flex-wrap gap-2 mt-2.5">
          <Button size="sm" icon={<Play size={12} />} onClick={onTry} disabled={busy}>
            Проверить на симуляторе
          </Button>
          {armed ? (
            <>
              <Button
                size="sm"
                variant="primary"
                onClick={() => {
                  setArmed(false);
                  onApply();
                }}
              >
                Подтвердить: изменить настройки модели
              </Button>
              <Button size="sm" variant="ghost" onClick={() => setArmed(false)}>
                Отмена
              </Button>
            </>
          ) : (
            <Button size="sm" variant="outline" onClick={() => setArmed(true)}>
              Применить к модели…
            </Button>
          )}
        </div>
      )}
    </div>
  );
}

export function LabView() {
  const snap = useStore((s) => s.snap)!;
  const call = useStore((s) => s.call);
  const toast = useStore((s) => s.toast);
  const [label, setLabel] = useState("");
  const [n, setN] = useState(10);
  const [hist, setHist] = useState<Measurement[]>([]);
  const [advice, setAdvice] = useState<Advice[] | null>(null);
  const [tried, setTried] = useState<TryResult | null>(null);
  const [sel, setSel] = useState<number[]>([]);
  const [cmp, setCmp] = useState<{ a: Measurement; b: Measurement; delta: [string, number][] } | null>(null);
  const [busy, setBusy] = useState(false);

  const loadHist = async () => setHist((await call<Measurement[]>("lab_history", {}, true)) ?? []);
  const loadAdvice = async () => setAdvice((await call<Advice[]>("lab_advice", {}, true)) ?? []);
  useEffect(() => {
    void loadHist();
    void loadAdvice();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const runTrial = async () => {
    setBusy(true);
    const m = await call<Measurement>("lab_trial", { n, label });
    setBusy(false);
    if (m) {
      toast(m.errors ? "err" : "ok", `Замер №${m.id}: ${m.n * 2} чтений, ошибок ${m.errors}`);
      await loadHist();
      await loadAdvice();
    }
  };
  const tryAdvice = async (a: Advice) => {
    setBusy(true);
    const r = await call<TryResult>("lab_try", { id: a.id, n });
    setBusy(false);
    if (r) {
      setTried(r);
      await loadHist();
    }
  };
  const apply = async (a: Advice) => {
    if (await call("lab_apply", { id: a.id })) {
      toast("ok", `Применено к модели: ${a.title}. Откат: ${a.rollback}`);
      await loadAdvice();
    }
  };
  const compare = async (ids: number[]) => {
    if (ids.length === 2) setCmp(await call("lab_compare", { a: ids[0], b: ids[1] }));
    else setCmp(null);
  };
  const toggle = (id: number) => {
    const next = sel.includes(id) ? sel.filter((x) => x !== id) : [...sel, id].slice(-2);
    setSel(next);
    void compare(next);
  };

  return (
    <div className="max-w-[1500px]">
      <PageHeader icon={<FlaskConical size={20} />} title="Опыты" subtitle="Замеры на виртуальном кристалле, рекомендации с основанием и откатом, история до и после изменений." />
      <div className="grid gap-4 xl:grid-cols-2">
        <div className="space-y-4 min-w-0">
          <Card title="Замер" icon={<Play size={15} />} subtitle="Серия чтений WIPER0 и STATUS на отдельном виртуальном кристалле с текущими настройками">
            <div className="flex flex-wrap items-center gap-2">
              <input
                className="h-8 flex-1 min-w-[180px] rounded-lg border border-line bg-panel2 px-2.5 text-[12.5px] outline-none focus:ring-1 focus:ring-accent"
                placeholder="Пояснение: что изменили (например, «нагрузка 10 кОм»)"
                value={label}
                onChange={(e) => setLabel(e.target.value)}
              />
              <span className="text-[12px] text-muted">повторов</span>
              <NumField value={n} min={1} max={1000} onCommit={setN} width="w-20" />
              <Button variant="primary" icon={<Play size={13} />} onClick={runTrial} disabled={busy}>
                Снять замер
              </Button>
            </div>
            <div className="mt-3">
              <Hint>
                Порядок опыта: снимите исходный замер, измените одну настройку, повторите при той же температуре и запишите пояснение. Подключённая плата в опыте не участвует — автоматические эксперименты только на симуляторе. Сейчас подключено: {snap.link.kind === "sim" ? "симулятор" : snap.link.name}.
              </Hint>
            </div>
          </Card>

          <Card
            title="Рекомендации"
            icon={<Lightbulb size={15} />}
            subtitle="По замечаниям модели, сверке чтением, статистике обмена и последнему замеру"
            actions={<Button size="sm" variant="ghost" icon={<RefreshCw size={13} />} title="Обновить" onClick={loadAdvice} />}
          >
            {advice == null ? null : advice.length === 0 ? (
              <Hint tone="ok">Замечаний нет. Снимите замер — по нему появятся рекомендации, если мультиметр симулятора разойдётся с моделью.</Hint>
            ) : (
              <div className="space-y-2.5">
                {advice.map((a) => (
                  <AdviceCard key={a.id} a={a} busy={busy} onTry={() => tryAdvice(a)} onApply={() => apply(a)} />
                ))}
              </div>
            )}
            <div className="mt-3">
              <Hint tone="warn">
                «Применить к модели» меняет только настройки расчёта (R_AB, напряжения, нагрузку) и записывает откат в журнал. На плату и в EEPROM ничего не пишется. Ручные шаги на стенде выполняет человек.
              </Hint>
            </div>
          </Card>

          {tried && (
            <Card title={`Проверка: ${tried.advice.title}`} icon={<Wrench size={15} />} subtitle={`Замеры №${tried.before.id} (до) и №${tried.after.id} (после), виртуальный кристалл`}>
              <table className="w-full text-[11.5px] num">
                <tbody>
                  {tried.delta.map(([k, v]) => (
                    <tr key={k} className="border-t border-line first:border-0">
                      <td className="py-1">{k}</td>
                      <td className="text-right" style={{ color: v === 0 ? undefined : "var(--fg)" }}>
                        {v > 0 ? "+" : ""}
                        {num(v)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </Card>
          )}
        </div>

        <div className="space-y-4 min-w-0">
          <Card
            title="История замеров"
            icon={<History size={15} />}
            subtitle="Отметьте два замера для сравнения"
            actions={
              hist.length > 0 && (
                <Button
                  size="sm"
                  variant="ghost"
                  icon={<Trash2 size={13} />}
                  title="Очистить историю"
                  onClick={async () => {
                    await call("lab_clear");
                    setSel([]);
                    setCmp(null);
                    await loadHist();
                  }}
                />
              )
            }
          >
            {hist.length === 0 ? (
              <Hint>История пуста. Она хранится рядом с настройками приложения и переживает перезапуск.</Hint>
            ) : (
              <div className="overflow-x-auto max-h-[520px] scroll-thin">
                <table className="w-full text-[11.5px] num">
                  <thead className="text-muted sticky top-0 bg-panel">
                    <tr>
                      <th />
                      <th className="text-left font-normal py-1">№</th>
                      <th className="text-left font-normal">Пояснение</th>
                      <th className="text-right font-normal">Код</th>
                      <th className="text-right font-normal">Ошибки</th>
                      <th className="text-right font-normal">R_WB</th>
                      <th className="text-right font-normal">Отклонение</th>
                      <th className="text-right font-normal">Кадр</th>
                      <th />
                    </tr>
                  </thead>
                  <tbody>
                    {[...hist].reverse().map((m) => (
                      <tr key={m.id} className="border-t border-line align-top">
                        <td className="py-1 pr-1">
                          <input type="checkbox" checked={sel.includes(m.id)} onChange={() => toggle(m.id)} />
                        </td>
                        <td className="py-1">{m.id}</td>
                        <td className="max-w-[220px]">
                          <div className="truncate" title={m.label}>
                            {m.label}
                          </div>
                          <div className="text-muted">{when(m.time)} · {m.settings.temp_c.toFixed(0)} °C</div>
                          <input
                            className="mt-0.5 w-full bg-transparent text-[11px] text-fg2 outline-none border-b border-transparent focus:border-line"
                            placeholder="заметка…"
                            defaultValue={m.note}
                            onBlur={(e) => e.target.value !== m.note && void call("lab_note", { id: m.id, note: e.target.value }, true).then(loadHist)}
                          />
                        </td>
                        <td className="text-right">{m.code}</td>
                        <td className="text-right" style={m.errors ? { color: "var(--err)" } : undefined}>
                          {m.errors}/{m.n * 2}
                        </td>
                        <td className="text-right">{fmtEng(m.rwb, "Ω", 4)}</td>
                        <td className="text-right">{pct(m.dev_pct)}</td>
                        <td className="text-right">{us(m.frame_us_mean)}</td>
                        <td className="pl-1">
                          <Button size="sm" variant="ghost" icon={<Trash2 size={11} />} title="Удалить" onClick={() => void call("lab_delete", { id: m.id }, true).then(loadHist)} />
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            )}
          </Card>

          {cmp && (
            <Card title={`Сравнение №${cmp.a.id} → №${cmp.b.id}`} icon={<GitCompare size={15} />} subtitle={`${cmp.a.label} → ${cmp.b.label}`}>
              <table className="w-full text-[11.5px] num">
                <tbody>
                  {cmp.delta.map(([k, v]) => (
                    <tr key={k} className="border-t border-line first:border-0">
                      <td className="py-1">{k}</td>
                      <td className="text-right">
                        {v > 0 ? "+" : ""}
                        {num(v)}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {cmp.a.settings.temp_c !== cmp.b.settings.temp_c && (
                <div className="mt-2">
                  <Hint tone="warn">Замеры сделаны при разной температуре — разница может быть вызвана дрейфом R_AB.</Hint>
                </div>
              )}
            </Card>
          )}
        </div>
      </div>
    </div>
  );
}
