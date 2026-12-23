use crate::diff::{Change, DiffReport};
use crate::report::ReportOptions;
use crate::theme::severity_style;

pub fn render(report: &DiffReport, options: ReportOptions) -> String {
    let changes_json = script_json(&report.changes, "[]");
    let stats_json = script_json(&report.statistics, "{}");
    let default_theme = options.theme;

    format!(
        r##"<!DOCTYPE html>
<html lang="en" data-theme="{default_theme}">
<head>
  <meta charset="UTF-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1.0" />
  <title>specquake — {old_title} → {new_title}</title>
  <link rel="preconnect" href="https://fonts.googleapis.com" />
  <link rel="preconnect" href="https://fonts.gstatic.com" crossorigin />
  <link href="https://fonts.googleapis.com/css2?family=Inter:wght@400;500;600;700&family=JetBrains+Mono:wght@400;500&display=swap" rel="stylesheet" />
  <style>
    :root {{
      --font-sans: 'Inter', system-ui, -apple-system, sans-serif;
      --font-mono: 'JetBrains Mono', ui-monospace, monospace;
      --radius: 12px;
      --radius-sm: 8px;
      --shadow: 0 1px 3px rgba(0,0,0,.08), 0 8px 24px rgba(0,0,0,.06);
      --transition: 180ms cubic-bezier(.4,0,.2,1);
    }}
    [data-theme="light"] {{
      --bg: #f8f9fc;
      --bg-elevated: #ffffff;
      --bg-subtle: #f1f3f9;
      --border: #e2e8f0;
      --text: #0f172a;
      --text-muted: #64748b;
      --accent: #7c5cff;
      --accent-soft: rgba(124,92,255,.1);
      --sidebar-width: 260px;
    }}
    [data-theme="dark"] {{
      --bg: #0b0d12;
      --bg-elevated: #12151c;
      --bg-subtle: #1a1f2b;
      --border: #2a3142;
      --text: #e8ecf4;
      --text-muted: #94a3b8;
      --accent: #9b87ff;
      --accent-soft: rgba(155,135,255,.12);
      --sidebar-width: 260px;
    }}
    * {{ box-sizing: border-box; margin: 0; padding: 0; }}
    html {{ scroll-behavior: smooth; }}
    body {{
      font-family: var(--font-sans);
      background: var(--bg);
      color: var(--text);
      line-height: 1.6;
      min-height: 100vh;
    }}
    .layout {{ display: flex; min-height: 100vh; }}
    .sidebar {{
      width: var(--sidebar-width);
      background: var(--bg-elevated);
      border-right: 1px solid var(--border);
      position: sticky;
      top: 0;
      height: 100vh;
      overflow-y: auto;
      padding: 1.5rem 1rem;
      flex-shrink: 0;
    }}
    .logo {{
      font-weight: 700;
      font-size: 1.1rem;
      letter-spacing: -0.02em;
      margin-bottom: .25rem;
      display: flex;
      align-items: center;
      gap: .5rem;
    }}
    .logo span {{ color: var(--accent); }}
    .logo-sub {{ font-size: .75rem; color: var(--text-muted); margin-bottom: 1.5rem; }}
    .nav-section {{ font-size: .7rem; text-transform: uppercase; letter-spacing: .08em; color: var(--text-muted); margin: 1rem 0 .5rem; font-weight: 600; }}
    .nav-link {{
      display: flex; align-items: center; gap: .5rem;
      padding: .5rem .75rem; border-radius: var(--radius-sm);
      color: var(--text-muted); text-decoration: none; font-size: .875rem;
      transition: all var(--transition); cursor: pointer; border: none; background: none; width: 100%; text-align: left;
    }}
    .nav-link:hover, .nav-link.active {{ background: var(--accent-soft); color: var(--accent); }}
    .main {{ flex: 1; min-width: 0; }}
    .topbar {{
      position: sticky; top: 0; z-index: 50;
      background: color-mix(in srgb, var(--bg) 85%, transparent);
      backdrop-filter: blur(12px);
      border-bottom: 1px solid var(--border);
      padding: .75rem 2rem;
      display: flex; align-items: center; gap: 1rem; flex-wrap: wrap;
    }}
    .search {{
      flex: 1; min-width: 200px; max-width: 420px;
      display: flex; align-items: center; gap: .5rem;
      background: var(--bg-subtle); border: 1px solid var(--border);
      border-radius: var(--radius-sm); padding: .5rem .75rem;
    }}
    .search input {{
      border: none; background: transparent; color: var(--text);
      font-family: inherit; font-size: .875rem; width: 100%; outline: none;
    }}
    .search kbd {{
      font-size: .65rem; padding: .15rem .4rem; border-radius: 4px;
      background: var(--bg-elevated); border: 1px solid var(--border); color: var(--text-muted);
    }}
    .btn {{
      display: inline-flex; align-items: center; gap: .4rem;
      padding: .5rem .9rem; border-radius: var(--radius-sm);
      border: 1px solid var(--border); background: var(--bg-elevated);
      color: var(--text); font-size: .8rem; font-weight: 500;
      cursor: pointer; transition: all var(--transition); font-family: inherit;
    }}
    .btn:hover {{ border-color: var(--accent); color: var(--accent); }}
    .btn-primary {{ background: var(--accent); color: #fff; border-color: var(--accent); }}
    .btn-primary:hover {{ filter: brightness(1.08); color: #fff; }}
    .content {{ padding: 2rem; max-width: 1200px; }}
    .hero {{
      margin-bottom: 2rem;
      animation: fadeUp .5s ease both;
    }}
    .hero h1 {{ font-size: 1.75rem; font-weight: 700; letter-spacing: -0.03em; margin-bottom: .5rem; }}
    .hero-meta {{ color: var(--text-muted); font-size: .9rem; }}
    .cards {{
      display: grid; grid-template-columns: repeat(auto-fit, minmax(200px, 1fr));
      gap: 1rem; margin-bottom: 2rem;
    }}
    .card {{
      background: var(--bg-elevated); border: 1px solid var(--border);
      border-radius: var(--radius); padding: 1.25rem;
      box-shadow: var(--shadow); animation: fadeUp .5s ease both;
    }}
    .card-label {{ font-size: .75rem; color: var(--text-muted); text-transform: uppercase; letter-spacing: .06em; font-weight: 600; margin-bottom: .5rem; }}
    .card-value {{ font-size: 2rem; font-weight: 700; letter-spacing: -0.03em; line-height: 1; }}
    .card-sub {{ font-size: .8rem; color: var(--text-muted); margin-top: .35rem; }}
    .score-ring {{
      width: 80px; height: 80px; border-radius: 50%; flex-shrink: 0;
      background: conic-gradient(var(--accent) calc(var(--score) * 1%), var(--bg-subtle) 0);
      display: flex; align-items: center; justify-content: center;
      position: relative;
    }}
    .score-ring::after {{
      content: attr(data-score);
      position: absolute; inset: 6px; border-radius: 50%;
      background: var(--bg-elevated);
      display: flex; align-items: center; justify-content: center;
      font-weight: 700; font-size: 1.25rem;
    }}
    .risk-critical {{ color: #ff6b6b; }}
    .risk-high {{ color: #ffa94d; }}
    .risk-medium {{ color: #ffd43b; }}
    .risk-low {{ color: #51cf66; }}
    .section {{ margin-bottom: 2.5rem; scroll-margin-top: 5rem; }}
    .section-header {{
      display: flex; align-items: center; justify-content: space-between;
      margin-bottom: 1rem; gap: 1rem; flex-wrap: wrap;
    }}
    .section-title {{ font-size: 1.15rem; font-weight: 600; letter-spacing: -0.02em; }}
    .filters {{ display: flex; gap: .5rem; flex-wrap: wrap; }}
    .chip {{
      padding: .35rem .7rem; border-radius: 999px; font-size: .75rem; font-weight: 500;
      border: 1px solid var(--border); background: var(--bg-subtle);
      cursor: pointer; transition: all var(--transition); color: var(--text-muted);
    }}
    .chip:hover, .chip.active {{ border-color: var(--accent); color: var(--accent); background: var(--accent-soft); }}
    .change-list {{ display: flex; flex-direction: column; gap: .75rem; }}
    .change-item {{
      background: var(--bg-elevated); border: 1px solid var(--border);
      border-radius: var(--radius); overflow: hidden;
      transition: all var(--transition);
      animation: fadeUp .4s ease both;
    }}
    .change-item:hover {{ border-color: color-mix(in srgb, var(--accent) 40%, var(--border)); }}
    .change-item.hidden {{ display: none; }}
    .change-header {{
      display: flex; align-items: flex-start; gap: 1rem;
      padding: 1rem 1.25rem; cursor: pointer; user-select: none;
    }}
    .badge {{
      font-size: .65rem; font-weight: 700; text-transform: uppercase;
      letter-spacing: .05em; padding: .25rem .55rem; border-radius: 6px;
      white-space: nowrap; flex-shrink: 0;
    }}
    .badge-breaking {{ background: rgba(255,107,107,.15); color: #ff6b6b; }}
    .badge-likely-breaking {{ background: rgba(255,169,77,.15); color: #ffa94d; }}
    .badge-warning {{ background: rgba(255,212,59,.15); color: #e6b800; }}
    .badge-safe {{ background: rgba(81,207,102,.15); color: #51cf66; }}
    .badge-information {{ background: rgba(116,192,252,.15); color: #74c0fc; }}
    .change-title {{ font-weight: 600; font-size: .95rem; margin-bottom: .15rem; }}
    .change-path {{ font-family: var(--font-mono); font-size: .78rem; color: var(--text-muted); word-break: break-all; }}
    .change-body {{
      display: none; padding: 0 1.25rem 1.25rem;
      border-top: 1px solid var(--border);
      animation: slideDown .2s ease;
    }}
    .change-item.expanded .change-body {{ display: block; }}
    .change-item.expanded .chevron {{ transform: rotate(90deg); }}
    .chevron {{ transition: transform var(--transition); color: var(--text-muted); margin-left: auto; flex-shrink: 0; }}
    .diff-grid {{
      display: grid; grid-template-columns: 1fr 1fr; gap: 1rem; margin-top: 1rem;
    }}
    @media (max-width: 768px) {{ .diff-grid {{ grid-template-columns: 1fr; }} .sidebar {{ display: none; }} }}
    .diff-panel {{
      background: var(--bg-subtle); border-radius: var(--radius-sm);
      padding: .75rem; font-family: var(--font-mono); font-size: .78rem;
      overflow-x: auto; white-space: pre-wrap; word-break: break-word;
    }}
    .diff-label {{ font-size: .7rem; text-transform: uppercase; letter-spacing: .06em; color: var(--text-muted); margin-bottom: .35rem; font-weight: 600; }}
    .diff-old {{ border-left: 3px solid #ff6b6b; }}
    .diff-new {{ border-left: 3px solid #51cf66; }}
    .impact-box {{
      margin-top: 1rem; padding: .75rem 1rem;
      background: var(--accent-soft); border-radius: var(--radius-sm);
      font-size: .85rem;
    }}
    .chart-bars {{ display: flex; flex-direction: column; gap: .6rem; }}
    .bar-row {{ display: flex; align-items: center; gap: .75rem; font-size: .8rem; }}
    .bar-label {{ width: 110px; color: var(--text-muted); flex-shrink: 0; }}
    .bar-track {{ flex: 1; height: 8px; background: var(--bg-subtle); border-radius: 4px; overflow: hidden; }}
    .bar-fill {{ height: 100%; border-radius: 4px; transition: width .6s ease; }}
    .bar-count {{ width: 30px; text-align: right; font-weight: 600; font-variant-numeric: tabular-nums; }}
    .timeline {{ position: relative; padding-left: 1.5rem; }}
    .timeline::before {{
      content: ''; position: absolute; left: 5px; top: 0; bottom: 0;
      width: 2px; background: var(--border);
    }}
    .timeline-item {{
      position: relative; margin-bottom: 1rem; padding-left: 1rem;
      animation: fadeUp .4s ease both;
    }}
    .timeline-item::before {{
      content: ''; position: absolute; left: -1.15rem; top: .45rem;
      width: 10px; height: 10px; border-radius: 50%;
      background: var(--accent); border: 2px solid var(--bg-elevated);
    }}
    .version-card {{
      background: linear-gradient(135deg, var(--accent-soft), transparent);
      border: 1px solid color-mix(in srgb, var(--accent) 30%, var(--border));
      border-radius: var(--radius); padding: 1.5rem; margin-bottom: 2rem;
    }}
    .version-bump {{ font-size: 2.5rem; font-weight: 800; color: var(--accent); letter-spacing: -0.04em; }}
    @keyframes fadeUp {{ from {{ opacity: 0; transform: translateY(8px); }} to {{ opacity: 1; transform: none; }} }}
    @keyframes slideDown {{ from {{ opacity: 0; }} to {{ opacity: 1; }} }}
    @media print {{
      .sidebar, .topbar {{ display: none; }}
      .change-body {{ display: block !important; }}
      body {{ background: #fff; color: #000; }}
    }}
  </style>
</head>
<body>
  <div class="layout">
    <aside class="sidebar">
      <div class="logo"><span>◆</span> specquake</div>
      <div class="logo-sub">API Compatibility Report</div>
      <div class="nav-section">Overview</div>
      <a class="nav-link active" href="#summary">Executive Summary</a>
      <a class="nav-link" href="#version">Version</a>
      <a class="nav-link" href="#statistics">Statistics</a>
      <a class="nav-link" href="#timeline">Timeline</a>
      <div class="nav-section">Changes</div>
      <a class="nav-link" href="#breaking">Breaking</a>
      <a class="nav-link" href="#all">All Changes</a>
    </aside>
    <div class="main">
      <header class="topbar">
        <div class="search">
          <svg width="16" height="16" fill="none" stroke="currentColor" stroke-width="2"><circle cx="7" cy="7" r="5"/><path d="M11 11l3 3"/></svg>
          <input type="search" id="search" placeholder="Search endpoints, schemas, severity…" autocomplete="off" />
          <kbd>/</kbd>
        </div>
        <button class="btn" id="theme-toggle" title="Toggle theme">◐ Theme</button>
        <button class="btn" id="expand-all">Expand all</button>
        <button class="btn" id="collapse-all">Collapse all</button>
        <button class="btn btn-primary" id="export-json">Export JSON</button>
      </header>
      <div class="content">
        <section class="hero" id="summary">
          <h1>{old_title} → {new_title}</h1>
          <p class="hero-meta">Generated {generated_at} · OpenAPI {old_openapi} → {new_openapi}</p>
        </section>
        <div class="cards">
          <div class="card">
            <div class="card-label">Compatibility Score</div>
            <div style="display:flex;align-items:center;gap:1rem">
              <div class="score-ring" style="--score:{score}" data-score="{score}"></div>
              <div>
                <div class="card-value">{score}/100</div>
                <div class="card-sub">Confidence {confidence:.0}%</div>
              </div>
            </div>
          </div>
          <div class="card">
            <div class="card-label">Risk Level</div>
            <div class="card-value risk-{risk_class}">{risk_level}</div>
            <div class="card-sub">{breaking_count} breaking · {warning_count} warnings</div>
          </div>
          <div class="card">
            <div class="card-label">Total Changes</div>
            <div class="card-value">{total_changes}</div>
            <div class="card-sub">{endpoints_added} added · {endpoints_removed} removed endpoints</div>
          </div>
          <div class="card">
            <div class="card-label">Version Suggestion</div>
            <div class="card-value" style="color:var(--accent)">{version_bump}</div>
            <div class="card-sub">{version_reason}</div>
          </div>
        </div>
        <section class="version-card" id="version">
          <div class="card-label">Recommended Version Bump</div>
          <div class="version-bump">{version_bump}</div>
          <p style="margin-top:.5rem;color:var(--text-muted)">{version_explanation}</p>
        </section>
        <section class="section" id="statistics">
          <div class="section-header">
            <h2 class="section-title">Statistics</h2>
          </div>
          <div class="card">
            <div class="chart-bars" id="severity-chart"></div>
          </div>
        </section>
        <section class="section" id="timeline">
          <div class="section-header"><h2 class="section-title">Change Timeline</h2></div>
          <div class="timeline" id="timeline-list"></div>
        </section>
        <section class="section" id="breaking">
          <div class="section-header">
            <h2 class="section-title">Breaking Changes</h2>
            <div class="filters" data-filter-group="severity">
              <button class="chip active" data-filter="all">All</button>
              <button class="chip" data-filter="BREAKING">Breaking</button>
              <button class="chip" data-filter="LIKELY_BREAKING">Likely</button>
              <button class="chip" data-filter="WARNING">Warnings</button>
            </div>
          </div>
          <div class="change-list" id="change-list"></div>
        </section>
        <section class="section" id="all" style="margin-top:3rem">
          <div class="section-header">
            <h2 class="section-title">All Changes</h2>
            <div class="filters" data-filter-group="category">
              <button class="chip active" data-cat="all">All</button>
              <button class="chip" data-cat="endpoint method">Endpoints</button>
              <button class="chip" data-cat="schema">Schemas</button>
              <button class="chip" data-cat="authentication security_scheme">Auth</button>
              <button class="chip" data-cat="request_body parameter">Requests</button>
              <button class="chip" data-cat="response header">Responses</button>
              <button class="chip" data-cat="server tag component example cookie other">Other</button>
            </div>
          </div>
          <div class="change-list" id="change-list-all"></div>
        </section>
      </div>
    </div>
  </div>
  <script>
    const CHANGES = {changes_json};
    const STATS = {stats_json};
    const REPORT = {report_json};

    const severityLabel = (s) => s.replace('_', ' ');
    const severityBadge = (s) => {{
      const map = {{ 'BREAKING':'breaking', 'LIKELY_BREAKING':'likely-breaking', 'WARNING':'warning', 'SAFE':'safe', 'INFORMATION':'information' }};
      return map[s] || 'information';
    }};

    function renderChange(c, i) {{
      const oldVal = c.old_value ? `<div class="diff-panel diff-old">${{esc(c.old_value)}}</div>` : '<div class="diff-panel diff-old" style="opacity:.5">—</div>';
      const newVal = c.new_value ? `<div class="diff-panel diff-new">${{esc(c.new_value)}}</div>` : '<div class="diff-panel diff-new" style="opacity:.5">—</div>';
      return `<article class="change-item" data-severity="${{c.severity}}" data-category="${{c.category}}" data-search="${{esc(severityLabel(c.severity) + ' ' + c.path + ' ' + c.title + ' ' + c.reason).toLowerCase()}}" style="animation-delay:${{i*30}}ms">
        <div class="change-header" onclick="this.parentElement.classList.toggle('expanded')">
          <span class="badge badge-${{severityBadge(c.severity)}}">${{severityLabel(c.severity)}}</span>
          <div style="flex:1;min-width:0">
            <div class="change-title">${{esc(c.title)}}</div>
            <div class="change-path">${{esc(c.path)}}</div>
          </div>
          <span class="chevron">▸</span>
        </div>
        <div class="change-body">
          <p style="margin-top:1rem;font-size:.9rem">${{esc(c.reason)}}</p>
          <div class="diff-grid">
            <div><div class="diff-label">Old value</div>${{oldVal}}</div>
            <div><div class="diff-label">New value</div>${{newVal}}</div>
          </div>
          <div class="impact-box"><strong>Impact:</strong> ${{esc(c.impact)}}<br/><strong style="display:block;margin-top:.5rem">Recommendation:</strong> ${{esc(c.recommendation)}}</div>
        </div>
      </article>`;
    }}

    function esc(s) {{ return String(s).replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/>/g,'&gt;').replace(/"/g,'&quot;'); }}

    const list = document.getElementById('change-list');
    const listAll = document.getElementById('change-list-all');
    CHANGES.forEach((c,i) => {{
      listAll.insertAdjacentHTML('beforeend', renderChange(c,i));
      if (['BREAKING','LIKELY_BREAKING','WARNING'].includes(c.severity))
        list.insertAdjacentHTML('beforeend', renderChange(c,i));
    }});

    const chart = document.getElementById('severity-chart');
    const colors = {{ 'BREAKING':'#ff6b6b', 'LIKELY_BREAKING':'#ffa94d', 'WARNING':'#ffd43b', 'SAFE':'#51cf66', 'INFORMATION':'#74c0fc' }};
    const maxCount = Math.max(...Object.values(STATS.by_severity || {{}}), 1);
    for (const [sev, count] of Object.entries(STATS.by_severity || {{}})) {{
      chart.insertAdjacentHTML('beforeend', `<div class="bar-row"><span class="bar-label">${{severityLabel(sev)}}</span><div class="bar-track"><div class="bar-fill" style="width:${{(count/maxCount)*100}}%;background:${{colors[sev]||'#999'}}"></div></div><span class="bar-count">${{count}}</span></div>`);
    }}

    const tl = document.getElementById('timeline-list');
    CHANGES.slice(0,20).forEach((c,i) => {{
      tl.insertAdjacentHTML('beforeend', `<div class="timeline-item" style="animation-delay:${{i*50}}ms"><strong>${{esc(c.title)}}</strong><div style="font-size:.8rem;color:var(--text-muted)">${{esc(c.path)}}</div></div>`);
    }});

    // Search applies to both lists; each group of chips applies to the list in its section.
    function applyFilters() {{
      const q = document.getElementById('search').value.trim().toLowerCase();
      const severity = document.querySelector('[data-filter].active').dataset.filter;
      const categories = document.querySelector('[data-cat].active').dataset.cat.split(' ');
      const matches = (el) => el.dataset.search.includes(q);
      list.querySelectorAll('.change-item').forEach(el => {{
        el.classList.toggle('hidden', !matches(el) || (severity !== 'all' && el.dataset.severity !== severity));
      }});
      listAll.querySelectorAll('.change-item').forEach(el => {{
        el.classList.toggle('hidden', !matches(el) || (categories[0] !== 'all' && !categories.includes(el.dataset.category)));
      }});
    }}
    document.getElementById('search').addEventListener('input', applyFilters);

    document.addEventListener('keydown', (e) => {{
      if (e.key === '/' && document.activeElement.tagName !== 'INPUT') {{ e.preventDefault(); document.getElementById('search').focus(); }}
      if (e.key === 'Escape') document.getElementById('search').blur();
    }});

    document.getElementById('theme-toggle').onclick = () => {{
      const html = document.documentElement;
      html.dataset.theme = html.dataset.theme === 'dark' ? 'light' : 'dark';
    }};

    document.getElementById('expand-all').onclick = () => document.querySelectorAll('.change-item').forEach(el => el.classList.add('expanded'));
    document.getElementById('collapse-all').onclick = () => document.querySelectorAll('.change-item').forEach(el => el.classList.remove('expanded'));
    document.getElementById('export-json').onclick = () => {{
      const blob = new Blob([JSON.stringify(REPORT, null, 2)], {{type:'application/json'}});
      const a = document.createElement('a'); a.href = URL.createObjectURL(blob); a.download = 'specquake-report.json'; a.click();
    }};

    document.querySelectorAll('[data-filter-group] .chip').forEach(chip => {{
      chip.onclick = () => {{
        chip.parentElement.querySelectorAll('.chip').forEach(c => c.classList.remove('active'));
        chip.classList.add('active');
        applyFilters();
      }};
    }});
  </script>
</body>
</html>"##,
        default_theme = default_theme,
        old_title = html_escape(&report.old_api.title),
        new_title = html_escape(&report.new_api.title),
        generated_at = html_escape(&report.generated_at),
        old_openapi = html_escape(&report.old_api.openapi_version),
        new_openapi = html_escape(&report.new_api.openapi_version),
        score = report.compatibility.score,
        confidence = report.compatibility.confidence * 100.0,
        risk_level = report.compatibility.risk_level.label(),
        risk_class = risk_class(report.compatibility.risk_level),
        breaking_count = report.compatibility.breaking_count,
        warning_count =
            report.compatibility.warning_count + report.compatibility.likely_breaking_count,
        total_changes = report.statistics.total_changes,
        endpoints_added = report.statistics.endpoints_added,
        endpoints_removed = report.statistics.endpoints_removed,
        version_bump = report.version_recommendation.bump.label(),
        version_reason = html_escape(&report.version_recommendation.reason),
        version_explanation = html_escape(&report.version_recommendation.explanation),
        changes_json = changes_json,
        stats_json = stats_json,
        report_json = script_json(report, "{}"),
    )
}

/// JSON that is safe inside a `<script>` element. Spec text may contain `</script>` or
/// `<!--`, which the HTML parser acts on even within a string literal. In JSON, `<` only
/// occurs inside strings, so escaping it leaves the data unchanged.
fn script_json<T: serde::Serialize>(value: &T, fallback: &str) -> String {
    serde_json::to_string(value)
        .unwrap_or_else(|_| fallback.into())
        .replace('<', "\\u003c")
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn risk_class(level: crate::diff::RiskLevel) -> &'static str {
    match level {
        crate::diff::RiskLevel::Critical => "critical",
        crate::diff::RiskLevel::High => "high",
        crate::diff::RiskLevel::Medium => "medium",
        crate::diff::RiskLevel::Low => "low",
    }
}

#[allow(dead_code)]
fn change_item_html(change: &Change, index: usize) -> String {
    let style = severity_style(change.severity);
    format!("<!-- {} {} {} -->", style.badge, change.title, index)
}
