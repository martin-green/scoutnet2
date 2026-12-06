<script lang="ts">
	// Modul Fakturering: avgifter, förhandsgranskning, omgång och fakturor för en kår, och för kansliet
	// betalningar (BgMax) och returpost.
	import { ApiError, fmtDate, fmtDateTime, shiftTerm, termKey } from '#lib/api/client.ts';
	import { bodyHref } from '#lib/bodies.ts';
	import ReturnScanner from '#lib/modules/billing/ReturnScanner.svelte';
	import { Term } from '#lib/modules/billing/term.ts';
	import {
		channelLabels,
		createRun,
		demoBgmax,
		fees as loadFees,
		importBgmax,
		invoiceStatus,
		invoices as loadInvoices,
		kr,
		pdfUrl,
		preview as loadPreview,
		runs as loadRuns,
		setFee,
		type FeeRow,
		type ImportResult,
		type InvoiceRow,
		type RunInfo,
		type RunPreview
	} from '#lib/modules/billing/api.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const body = $derived(data.body);
	const key = $derived(`${body.kind}-${body.number}`);
	const isGroup = $derived(body.kind === 'group');
	const canRuns = $derived(body.permissions.includes('billing_runs'));
	const canFees = $derived(body.permissions.includes('billing_fees'));

	let term = $state<string | undefined>(undefined);
	let fees = $state<FeeRow[]>([]);
	let pre = $state<RunPreview | null>(null);
	let invs = $state<InvoiceRow[]>([]);
	let show = $state<'open' | 'all' | 'returned'>('open');
	const shown = $derived(
		invs.filter((i) => show === 'all' || (show === 'open' ? i.status === 'open' : !!i.returned_at))
	);
	let allRuns = $state<RunInfo[]>([]);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let busy = $state(false);

	const message = (e: unknown) =>
		e instanceof ApiError && e.problem?.code === 'step_up_required'
			? 'Kräver färsk inloggning med MFA. Logga in igen.'
			: e instanceof ApiError
				? (e.problem?.detail ?? e.message)
				: String(e);

	async function load() {
		error = null;
		try {
			if (isGroup) {
				pre = await loadPreview(key, term);
				const t = termKey(pre.term);
				[fees, invs] = await Promise.all([loadFees(key, t), loadInvoices(key, t)]);
			} else {
				allRuns = await loadRuns(key);
			}
		} catch (e) {
			error = message(e);
		}
	}
	$effect(() => {
		void key;
		void term;
		load();
	});

	// Avgifter
	let newLabel = $state('');
	let newGroup = $state('');
	let newAmount = $state(0);
	async function saveFee(label: string, fee_group: string | null, kronor: number) {
		if (!pre) return;
		busy = true;
		error = null;
		try {
			await setFee(key, { term: termKey(pre.term), label, fee_group, amount_ore: Math.round(kronor * 100) });
			newLabel = '';
			newGroup = '';
			newAmount = 0;
			await load();
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}
	const owners = $derived.by(() => {
		const out = new Map<string, FeeRow[]>();
		for (const f of fees) out.set(f.owner_name, [...(out.get(f.owner_name) ?? []), f]);
		return [...out.entries()];
	});
	const groupShare = $derived(pre?.by_owner.find((o) => o.owner_kind === 'group')?.total_ore ?? 0);
	const warned = $derived(pre?.invoices.filter((i) => i.warnings.length > 0) ?? []);

	async function run() {
		if (!pre || !confirm(`Skapa ${pre.invoices.length} fakturor för ${pre.term} på ${kr(pre.total_ore)}?`)) return;
		busy = true;
		error = null;
		try {
			const r = await createRun(key, termKey(pre.term));
			notice = `Omgången är skapad: ${r.invoice_count} fakturor på ${kr(r.total_ore)}.`;
			await load();
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	// Betalningar
	let bgFile = $state<{ filename: string; content: string } | null>(null);
	let imported = $state<ImportResult | null>(null);
	async function demo() {
		try {
			bgFile = await demoBgmax(key);
		} catch (e) {
			error = message(e);
		}
	}
	async function pickFile(e: Event) {
		const f = (e.currentTarget as HTMLInputElement).files?.[0];
		if (f) bgFile = { filename: f.name, content: await f.text() };
	}
	async function doImport() {
		if (!bgFile) return;
		busy = true;
		error = null;
		try {
			imported = await importBgmax(bgFile.filename, bgFile.content);
			bgFile = null;
			await load();
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}
</script>

<header class="head">
	<div>
		<h1>Fakturering <span class="muted">– {body.name}</span></h1>
		{#if !isGroup}<p class="muted">Kansliet: omgångar för alla kårer, inbetalningar och returpost.</p>{/if}
	</div>
	{#if isGroup && pre}
		<div class="term">
			<button class="btn ghost" onclick={() => pre && (term = termKey(shiftTerm(pre.term, -1)))} aria-label="Föregående termin">‹</button>
			<strong>{pre.term}</strong>
			<button class="btn ghost" onclick={() => pre && (term = termKey(shiftTerm(pre.term, 1)))} aria-label="Nästa termin">›</button>
		</div>
	{/if}
</header>

{#if error}<p class="card error" role="alert">{error}</p>{/if}
{#if notice}<p class="card notice" aria-live="polite">{notice}</p>{/if}

{#if isGroup && pre}
	<section class="card">
		<h2>Avgifter {pre.term}</h2>
		<p class="muted small">Varje nivå sätter sin avgift. En rad för en avgiftsgrupp (t.ex. Ledare) gäller före raden för alla.</p>
		<table>
			<thead><tr><th>Nivå</th><th>Avgift</th><th>Avgiftsgrupp</th><th class="num">Belopp</th></tr></thead>
			<tbody>
				{#each owners as [owner, rows] (owner)}
					{#each rows as f, i (f.id)}
						<tr>
							<td>{i === 0 ? owner : ''}</td>
							<td>{f.label}</td>
							<td>{f.fee_group ?? 'Alla'}</td>
							<td class="num">
								{#if f.can_edit && !pre.run}
									<input class="input amount" type="number" min="0" step="1" value={f.amount_ore / 100}
										onchange={(e) => saveFee(f.label, f.fee_group ?? null, Number(e.currentTarget.value))} aria-label="Belopp i kronor" /> kr
								{:else}{kr(f.amount_ore)}{/if}
							</td>
						</tr>
					{/each}
				{/each}
			</tbody>
		</table>
		{#if canFees && !pre.run}
			<form class="row add" onsubmit={(e) => (e.preventDefault(), saveFee(newLabel, newGroup || null, newAmount))}>
				<label class="field">Ny avgift för kåren<input class="input" bind:value={newLabel} placeholder="t.ex. Båtförsäkring" maxlength="60" required /></label>
				<label class="field">Avgiftsgrupp<input class="input" bind:value={newGroup} placeholder="Alla" /></label>
				<label class="field">Kronor<input class="input amount" type="number" min="0" bind:value={newAmount} /></label>
				<button class="btn" disabled={busy || !newLabel.trim()}>Lägg till</button>
			</form>
		{/if}
	</section>

	{#if pre.run}
		{@const r = pre.run}
		<section class="card">
			<h2>Omgången {Term(r.term_id)}</h2>
			<div class="stats">
				<div><span class="num-big">{r.invoice_count}</span><span class="muted">fakturor</span></div>
				<div><span class="num-big">{kr(r.total_ore)}</span><span class="muted">totalt</span></div>
				<div><span class="num-big">{r.paid}</span><span class="muted">betalda ({kr(r.paid_ore)})</span></div>
				<div><span class="num-big">{r.returned}</span><span class="muted">returpost</span></div>
			</div>
			<p class="muted small">Skapad {fmtDateTime(r.created_at)} · brytdatum {fmtDate(r.cutoff)} · förfaller {fmtDate(r.due_date)}</p>
		</section>
	{:else}
		<section class="card">
			<h2>Så här blir fakturorna för {pre.term}</h2>
			<p class="lead">
				<strong>{pre.invoices.length} fakturor, {kr(pre.total_ore)}</strong>, varav kårens del {kr(groupShare)}.
				{pre.free} är avgiftsfria{pre.already_paid ? ` och ${pre.already_paid} har redan betalat` : ''}.
			</p>
			<p>
				{#each pre.by_owner as o (o.owner_name)}<span class="badge">{o.owner_name}: {kr(o.total_ore)}</span> {/each}
				{#each Object.entries(pre.by_channel) as [c, n] (c)}<span class="badge blue">{channelLabels[c] ?? c}: {n}</span> {/each}
			</p>
			{#if warned.length}
				<details open>
					<summary>{warned.length} varningar</summary>
					<ul class="small">{#each warned as w (w.person_id)}<li><strong>{w.name}</strong>: {w.warnings.join(' ')}</li>{/each}</ul>
				</details>
			{/if}
			<details>
				<summary>Alla {pre.invoices.length} fakturor</summary>
				<table>
					<thead><tr><th>Medlem</th><th>Betalare</th><th>Kanal</th><th class="num">Belopp</th></tr></thead>
					<tbody>
						{#each pre.invoices as i (i.person_id)}
							<tr><td>{i.name}{#if i.fee_group} <span class="muted small">({i.fee_group})</span>{/if}</td><td>{i.payer_name}</td><td>{channelLabels[i.channel] ?? i.channel}</td><td class="num">{kr(i.total_ore)}</td></tr>
						{/each}
					</tbody>
				</table>
			</details>
			{#if canRuns}
				<button class="btn primary" disabled={busy || pre.invoices.length === 0} onclick={run}>Skapa omgången ({pre.invoices.length} fakturor)</button>
				<p class="muted small">Kräver färsk inloggning. En omgång kan bara skapas en gång per kår och termin.</p>
			{:else}
				<p class="muted small">Kansliet skapar omgången. Avgifterna låses när den är skapad.</p>
			{/if}
		</section>
	{/if}

	{#if invs.length}
		<section class="card">
			<div class="listhead">
				<h2>Fakturor {pre.term}</h2>
				<label class="field">Visa
					<select class="input" bind:value={show}>
						<option value="open">Obetalda ({invs.filter((i) => i.status === 'open').length})</option>
						<option value="returned">Returpost ({invs.filter((i) => i.returned_at).length})</option>
						<option value="all">Alla ({invs.length})</option>
					</select>
				</label>
			</div>
			<table>
				<thead><tr><th>Medlem</th><th>Betalare</th><th>Kanal</th><th class="num">Belopp</th><th>Status</th><th></th></tr></thead>
				<tbody>
					{#each shown as i (i.id)}
						{@const st = invoiceStatus[i.status]}
						<tr>
							<td>{i.name}</td>
							<td>{i.payer_name}</td>
							<td>{channelLabels[i.channel] ?? i.channel}{#if i.returned_at} <span class="badge red">Returpost</span>{/if}</td>
							<td class="num">{kr(i.amount_ore)}</td>
							<td>
								<span class="badge {st?.tone}">{st?.label ?? i.status}</span>
								{#if i.status === 'open' && i.paid_ore > 0}<span class="muted small">{kr(i.paid_ore)} betalt</span>{/if}
								{#if i.payments.length}<div class="muted small">{i.payments.join('; ')}</div>{/if}
							</td>
							<td><a class="small" href={pdfUrl(i.id)} target="_blank" rel="noopener">PDF</a></td>
						</tr>
					{/each}
				</tbody>
			</table>
		</section>
	{/if}
{:else if !isGroup}
	<section class="card">
		<h2>Omgångar</h2>
		{#if allRuns.length === 0}
			<p class="muted">Inga omgångar ännu. Öppna en kår och välj Fakturering för att förhandsgranska och skapa en.</p>
		{:else}
			<table>
				<thead><tr><th>Kår</th><th>Termin</th><th class="num">Fakturor</th><th class="num">Belopp</th><th class="num">Betalda</th><th class="num">Returpost</th></tr></thead>
				<tbody>
					{#each allRuns as r (r.id)}
						<tr><td>{r.group_name}</td><td>{Term(r.term_id)}</td><td class="num">{r.invoice_count}</td><td class="num">{kr(r.total_ore)}</td><td class="num">{r.paid}</td><td class="num">{r.returned}</td></tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</section>
{/if}

{#if canRuns}
	<section class="card">
		<h2>Inbetalningar (BgMax)</h2>
		<p class="muted small">Läs in Bankgirots fil. Betalningar med känd OCR knyts till fakturan, delbetalningar (t.ex. från Fritidskortet) summeras, och resten blir avvikelser.</p>
		<div class="row">
			<input type="file" accept=".txt,.bgm,text/plain" onchange={pickFile} aria-label="BgMax-fil" />
			{#if isGroup}<button class="btn" onclick={demo}>Skapa exempelfil för kåren</button>{/if}
		</div>
		{#if bgFile}
			<p class="small">{bgFile.filename} ({bgFile.content.split('\n').filter((l) => l.startsWith('20')).length} betalningar)</p>
			<pre class="mono">{bgFile.content.split('\n').slice(0, 8).join('\n')}{bgFile.content.split('\n').length > 8 ? '\n…' : ''}</pre>
			<button class="btn primary" disabled={busy} onclick={doImport}>Läs in</button>
		{/if}
		{#if imported}
			<p><strong>{imported.payments} betalningar, {kr(imported.total_ore)}:</strong> {imported.matched} matchade, {imported.deviations} avvikelser, {imported.paid_invoices} fakturor blev betalda.</p>
			<table>
				<thead><tr><th>OCR</th><th>Betalare</th><th>Källa</th><th class="num">Belopp</th><th>Resultat</th></tr></thead>
				<tbody>
					{#each imported.rows as p, i (i)}
						<tr>
							<td class="mono small">{p.reference}</td>
							<td>{p.payer}{#if p.member}<div class="muted small">för {p.member}</div>{/if}</td>
							<td>{p.source === 'fritidskortet' ? 'Fritidskortet' : 'Bankgiro'}</td>
							<td class="num">{kr(p.amount_ore)}</td>
							<td><span class="badge {p.status === 'matched' ? 'green' : 'red'}">{p.status === 'matched' ? 'Matchad' : 'Avvikelse'}</span> {#if p.note}<span class="muted small">{p.note}</span>{/if}</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</section>
	<ReturnScanner />
{:else if !isGroup}
	<p class="muted">Kansliet läser in betalningar och returpost. <a href={bodyHref(body)}>Tillbaka</a></p>
{/if}

<style>
	h1 .muted {
		font-weight: 400;
	}
	.head {
		display: flex;
		justify-content: space-between;
		align-items: flex-start;
		gap: var(--space-3);
		flex-wrap: wrap;
	}
	.listhead {
		display: flex;
		justify-content: space-between;
		align-items: flex-end;
		gap: var(--space-3);
	}
	.term {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	section.card {
		margin-bottom: var(--space-4);
	}
	h2 {
		margin-top: 0;
	}
	table {
		width: 100%;
		border-collapse: collapse;
		font-size: 0.9rem;
	}
	th {
		text-align: left;
		color: var(--muted);
		font-weight: 600;
		padding: 6px 8px;
		border-bottom: 1px solid var(--border);
	}
	td {
		padding: 6px 8px;
		border-bottom: 1px solid var(--border);
		vertical-align: top;
	}
	.num {
		text-align: right;
		white-space: nowrap;
		font-variant-numeric: tabular-nums;
	}
	.amount {
		width: 6em;
		text-align: right;
	}
	.row {
		display: flex;
		gap: var(--space-3);
		flex-wrap: wrap;
		align-items: flex-end;
	}
	.add {
		margin-top: var(--space-3);
	}
	.field {
		display: flex;
		flex-direction: column;
		gap: 4px;
		font-size: 0.88rem;
		color: var(--muted);
	}
	.field .input {
		color: var(--text);
	}
	.stats {
		display: flex;
		gap: var(--space-5);
		flex-wrap: wrap;
	}
	.stats div {
		display: flex;
		flex-direction: column;
	}
	.num-big {
		font-size: 1.6rem;
		font-weight: 700;
	}
	.lead {
		font-size: 1.05rem;
	}
	summary {
		cursor: pointer;
		color: var(--primary);
		margin: var(--space-2) 0;
	}
	pre {
		background: var(--sn-gray-100);
		color: #1d2b30;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-control);
		overflow-x: auto;
		font-size: 0.75rem;
	}
	.notice {
		border-left: 4px solid var(--sn-green);
	}
	.error {
		color: var(--sn-red);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
