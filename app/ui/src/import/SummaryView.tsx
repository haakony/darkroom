import type { ImportJob } from "../api/client";
import { headline, LIST_CAP, summarySections, unmappedGroups } from "./summary";

/** What an import did, or would do, as titled sections. */
export function Summary({ summary }: { summary: NonNullable<ImportJob["summary"]> }) {
  const groups = unmappedGroups(summary);
  const unmapped = summary.files.unmapped.length;
  return (
    <div className="im-summary">
      <div className="im-headline">{headline(summary)}</div>
      {summarySections(summary).map((s) => (
        <section key={s.title} className="im-section">
          <div className="im-title">{s.title}</div>
          {s.rows.map((r, i) => (
            <div key={i} className={`im-row${r.warn ? " warn" : ""}`}>
              <span className="im-label" title={r.full}>
                {r.label}
              </span>
              <span className="im-value">{r.value}</span>
            </div>
          ))}
          {s.items && s.items.length > 0 && (
            <ul className="im-items">
              {s.items.map((t, i) => (
                <li key={i}>{t}</li>
              ))}
              {!!s.more && <li className="dim">…and {s.more.toLocaleString()} more</li>}
            </ul>
          )}
        </section>
      ))}
      {unmapped > 0 && (
        <details className="im-section im-unmapped">
          <summary className="im-title">
            Files not matched ({unmapped.toLocaleString()}
            {unmapped >= LIST_CAP ? "+, first ones listed" : ""})
          </summary>
          {groups.map((g) => (
            <div key={g.reason}>
              <div className="dim im-reason">
                {g.reason} · {g.paths.length.toLocaleString()}
              </div>
              <ul className="im-items mono">
                {g.paths.map((p) => (
                  <li key={p}>{p}</li>
                ))}
              </ul>
            </div>
          ))}
        </details>
      )}
      <div className="dim im-foot">Lightroom catalog version {summary.version || "unknown"}</div>
    </div>
  );
}
