<script lang="ts">
	// Modul E-postlistor för en kår eller avdelning: listor, skriv utskick och skickade utskick.
	import { api, ApiError, fmtDateTime, type SavedView } from '#lib/api/client.ts';
	import MessageView from '#lib/modules/mailing_lists/MessageView.svelte';
	import {
		audienceLabels,
		categoryLabels,
		createList,
		deleteList,
		mailLists,
		message,
		messages,
		previewMessage,
		readBase64,
		sendMessage,
		type ListInfo,
		type MessageDetail,
		type MessageSummary,
		type Preview
	} from '#lib/modules/mailing_lists/api.ts';
	import type { PageProps } from './$types';

	let { data }: PageProps = $props();
	const body = $derived(data.body);
	const key = $derived(`${body.kind}-${body.number}`);
	const canManage = $derived(body.permissions.includes('mailing_lists_manage'));

	type Tab = 'listor' | 'skriv' | 'skickat';
	let tab = $state<Tab>('listor');
	let lists = $state<ListInfo[] | null>(null);
	let sent = $state<MessageSummary[]>([]);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	let busy = $state(false);

	const message_ = (e: unknown) => (e instanceof ApiError ? (e.problem?.detail ?? e.message) : String(e));

	async function load() {
		try {
			[lists, sent] = await Promise.all([mailLists(key), messages(key)]);
		} catch (e) {
			error = message_(e);
		}
	}
	$effect(() => {
		void key;
		lists = null;
		load();
	});

	// --- Skriv utskick
	let chosen = $state<string[]>([]);
	let subject = $state('');
	let text = $state('Hej {förnamn}!\n\n');
	let category = $state('information');
	let files = $state<File[]>([]);
	let preview = $state<Preview | null>(null);
	let previewFor = $state(0);
	let textarea = $state<HTMLTextAreaElement | null>(null);

	const draft = $derived({ lists: chosen, subject, body: text, category, preview_for: previewFor });
	const fileSize = $derived(files.reduce((n, f) => n + f.size, 0));

	let timer: ReturnType<typeof setTimeout> | undefined;
	$effect(() => {
		const d = { ...draft };
		clearTimeout(timer);
		if (d.lists.length === 0) {
			preview = null;
			return;
		}
		timer = setTimeout(async () => {
			try {
				preview = await previewMessage(key, d);
			} catch (e) {
				error = message_(e);
			}
		}, 400);
	});

	function wrap(before: string, after = before, placeholder = 'text') {
		if (!textarea) return;
		const { selectionStart: a, selectionEnd: b } = textarea;
		const selected = text.slice(a, b) || placeholder;
		text = text.slice(0, a) + before + selected + after + text.slice(b);
		requestAnimationFrame(() => textarea?.focus());
	}
	function line(prefix: string) {
		if (!textarea) return;
		const a = textarea.selectionStart;
		const start = text.lastIndexOf('\n', a - 1) + 1;
		text = text.slice(0, start) + prefix + text.slice(start);
	}

	async function send(test: boolean) {
		if (!preview) return;
		if (!test && !confirm(`Skicka "${subject}" till ${preview.recipients.length} mottagare?`)) return;
		busy = true;
		error = null;
		notice = null;
		try {
			const attachments = await Promise.all(files.map(async (f) => ({ filename: f.name, data: await readBase64(f) })));
			const s = await sendMessage(key, { ...draft, attachments, test });
			notice = test
				? 'Testutskicket är skickat till din e-post.'
				: `Utskicket skickas till ${s.recipient_count} mottagare. Följ leveransen under Skickat.`;
			if (!test) {
				subject = '';
				text = 'Hej {förnamn}!\n\n';
				files = [];
				chosen = [];
				tab = 'skickat';
			}
			sent = await messages(key);
		} catch (e) {
			error = message_(e);
		} finally {
			busy = false;
		}
	}

	// --- Ny lista från en sparad vy
	let views = $state<SavedView[]>([]);
	let newName = $state('');
	let newView = $state('');
	let newAudience = $state('guardians');
	$effect(() => {
		if (!canManage) return;
		api.views(key, 'members')
			.then((v) => (views = v))
			.catch(() => (views = []));
	});
	async function addList(e: SubmitEvent) {
		e.preventDefault();
		const v = views.find((x) => x.id === newView);
		if (!v) return;
		busy = true;
		error = null;
		try {
			await createList(key, { name: newName.trim() || v.name, query: v.query, audience: newAudience });
			newName = '';
			newView = '';
			lists = await mailLists(key);
		} catch (err) {
			error = message_(err);
		} finally {
			busy = false;
		}
	}
	async function removeList(l: ListInfo) {
		if (!confirm(`Ta bort listan "${l.name}"? Skickade utskick finns kvar i arkivet.`)) return;
		try {
			await deleteList(l.key.split(':')[1]);
			lists = await mailLists(key);
		} catch (e) {
			error = message_(e);
		}
	}

	// --- Skickat
	let open = $state<MessageDetail | null>(null);
	async function show(id: string) {
		try {
			open = await message(id);
		} catch (e) {
			error = message_(e);
		}
	}

	async function copy(t: string) {
		await navigator.clipboard.writeText(t);
		notice = `${t} är kopierad.`;
	}
	const groups = $derived.by(() => {
		const out = new Map<string, ListInfo[]>();
		for (const l of lists ?? []) out.set(l.owner_name, [...(out.get(l.owner_name) ?? []), l]);
		return [...out.entries()];
	});
</script>

<header class="head">
	<h1>E-post <span class="muted">– {body.name}</span></h1>
	<nav class="tabs" aria-label="E-post">
		<button class="tab" class:on={tab === 'listor'} onclick={() => (tab = 'listor')}>Listor</button>
		<button class="tab" class:on={tab === 'skriv'} onclick={() => (tab = 'skriv')}>Skriv utskick</button>
		<button class="tab" class:on={tab === 'skickat'} onclick={() => (tab = 'skickat')}>Skickat {sent.length ? `(${sent.length})` : ''}</button>
	</nav>
</header>

{#if error}<p class="card error" role="alert">{error}</p>{/if}
{#if notice}<p class="card notice" aria-live="polite">{notice}</p>{/if}

{#if tab === 'listor'}
	{#if !lists}
		<p class="muted">Laddar…</p>
	{:else}
		<p class="muted lead">
			Listorna följer placeringar, roller och vårdnadshavare av sig själva. Skriv till listans adress från din vanliga e-post,
			eller skriv ett utskick här. Den som finns i flera listor får ett meddelande.
		</p>
		{#each groups as [owner, items] (owner)}
			<section class="card">
				<h2>{owner}</h2>
				<table>
					<thead><tr><th>Lista</th><th>Adress</th><th>Går till</th><th>Mottagare</th><th></th></tr></thead>
					<tbody>
						{#each items as l (l.key)}
							<tr>
								<td><strong>{l.name}</strong>{#if l.kind === 'custom'} <span class="badge blue">Egen</span>{/if}<div class="muted small">{l.description}</div></td>
								<td><button class="link mono small" onclick={() => copy(l.address)} title="Kopiera">{l.address}</button></td>
								<td>{audienceLabels[l.audience] ?? l.audience}</td>
								<td>
									{l.recipients}
									{#if l.missing_email > 0}<span class="badge accent" title="Saknar e-postadress">{l.missing_email} utan e-post</span>{/if}
								</td>
								<td class="actions">
									{#if l.can_send}<button class="btn small" onclick={() => ((chosen = [l.key]), (tab = 'skriv'))}>Skriv</button>{/if}
									{#if l.can_delete}<button class="btn ghost small" onclick={() => removeList(l)}>Ta bort</button>{/if}
								</td>
							</tr>
						{/each}
					</tbody>
				</table>
			</section>
		{/each}
		{#if canManage}
			<section class="card">
				<h2>Ny lista från en sparad vy</h2>
				{#if views.length === 0}
					<p class="muted">Spara en vy i <a href="medlemmar">Medlemmar</a> (filter som "spårare och upptäckare"), så kan den bli en lista här.</p>
				{:else}
					<form class="row" onsubmit={addList}>
						<label class="field">Sparad vy
							<select class="input" bind:value={newView} required>
								<option value="" disabled>Välj…</option>
								{#each views as v (v.id)}<option value={v.id}>{v.name}</option>{/each}
							</select>
						</label>
						<label class="field">Går till
							<select class="input" bind:value={newAudience}>
								{#each Object.entries(audienceLabels) as [k, label] (k)}<option value={k}>{label}</option>{/each}
							</select>
						</label>
						<label class="field">Namn (valfritt)<input class="input" bind:value={newName} maxlength="80" /></label>
						<button class="btn primary" disabled={busy || !newView}>Skapa lista</button>
					</form>
					<p class="muted small">Listan räknas om varje gång den används, så den följer vem som matchar urvalet.</p>
				{/if}
			</section>
		{/if}
	{/if}
{:else if tab === 'skriv'}
	<div class="compose">
		<section class="card">
			<fieldset>
				<legend>Till</legend>
				{#each (lists ?? []).filter((l) => l.can_send) as l (l.key)}
					<label class="check"><input type="checkbox" value={l.key} bind:group={chosen} /> {l.name} <span class="muted small">({l.recipients})</span></label>
				{/each}
			</fieldset>
			<div class="row">
				<label class="field grow">Ämne<input class="input" bind:value={subject} maxlength="200" placeholder="t.ex. Hajk i helgen" /></label>
				<label class="field">Kategori
					<select class="input" bind:value={category}>
						{#each Object.entries(categoryLabels) as [k, label] (k)}<option value={k}>{label}</option>{/each}
					</select>
				</label>
			</div>
			<div class="toolbar" role="toolbar" aria-label="Formatering">
				<button class="btn small" onclick={() => line('# ')} title="Rubrik">Rubrik</button>
				<button class="btn small" onclick={() => wrap('**')} title="Fet"><strong>F</strong></button>
				<button class="btn small" onclick={() => wrap('*')} title="Kursiv"><em>K</em></button>
				<button class="btn small" onclick={() => line('- ')}>• Lista</button>
				<button class="btn small" onclick={() => wrap('[', '](https://)', 'länktext')}>Länk</button>
				<span class="sep"></span>
				<button class="btn small ghost" onclick={() => wrap('{förnamn}', '', '')}>{'{förnamn}'}</button>
				<button class="btn small ghost" onclick={() => wrap('{barnets_namn}', '', '')}>{'{barnets_namn}'}</button>
				<button class="btn small ghost" onclick={() => wrap('{avdelning}', '', '')}>{'{avdelning}'}</button>
			</div>
			<textarea class="input" bind:this={textarea} bind:value={text} rows="12" aria-label="Text"></textarea>
			<label class="field">Bilagor (PDF, bilder, kalenderfiler, högst 700 kB)
				<input type="file" multiple accept=".pdf,.png,.jpg,.jpeg,.gif,.ics" onchange={(e) => (files = [...(e.currentTarget.files ?? [])])} />
			</label>
			{#if fileSize > 700 * 1024}<p class="error small">Bilagorna är för stora ({Math.round(fileSize / 1024)} kB).</p>{/if}
			<div class="row">
				<button class="btn" disabled={busy || !preview || !subject.trim()} onclick={() => send(true)}>Skicka test till mig</button>
				<button class="btn primary" disabled={busy || !preview?.recipients.length || !subject.trim() || !!preview?.warnings.length || fileSize > 700 * 1024} onclick={() => send(false)}>
					Skicka till {preview?.recipients.length ?? 0} mottagare
				</button>
			</div>
		</section>
		<section class="card">
			<h2>Förhandsvisning</h2>
			{#if !preview}
				<p class="muted">Välj en eller flera listor.</p>
			{:else}
				{#each preview.warnings as w (w)}<p class="warn">⚠ {w}</p>{/each}
				<label class="field">Visa för
					<select class="input" bind:value={previewFor}>
						{#each preview.recipients as r, i (i)}<option value={i}>{r.name} – {r.reasons[0]}</option>{/each}
					</select>
				</label>
				<p class="muted small">Från: {preview.from}</p>
				<iframe title="Förhandsvisning" sandbox="" srcdoc={preview.html}></iframe>
				{#if preview.missing_email.length > 0}
					<details>
						<summary>{preview.missing_email.length} saknar e-post och får inget</summary>
						<ul class="small">{#each preview.missing_email as r, i (i)}<li>{r.name} – {r.reasons.join(', ')}</li>{/each}</ul>
					</details>
				{/if}
			{/if}
		</section>
	</div>
{:else}
	{#if open}
		<section class="card"><MessageView detail={open} onclose={() => (open = null)} /></section>
	{/if}
	<section class="card">
		{#if sent.length === 0}
			<p class="muted">Inga utskick ännu.</p>
		{:else}
			<table>
				<thead><tr><th>Skickat</th><th>Ämne</th><th>Till</th><th>Avsändare</th><th>Leverans</th></tr></thead>
				<tbody>
					{#each sent as m (m.id)}
						<tr>
							<td>{fmtDateTime(m.created_at)}</td>
							<td><button class="link" onclick={() => show(m.id)}>{m.subject}</button>{#if m.is_test} <span class="badge">Test</span>{/if}{#if m.attachments} 📎{/if}</td>
							<td class="small">{m.list_names.join(', ')}</td>
							<td>{m.sender_name}</td>
							<td>
								<span class="badge green">{m.sent} skickade</span>
								{#if m.pending}<span class="badge accent">{m.pending} väntar</span>{/if}
								{#if m.failed}<span class="badge red">{m.failed} misslyckades</span>{/if}
							</td>
						</tr>
					{/each}
				</tbody>
			</table>
		{/if}
	</section>
{/if}

<style>
	h1 .muted {
		font-weight: 400;
	}
	.head {
		display: flex;
		justify-content: space-between;
		align-items: flex-end;
		flex-wrap: wrap;
		gap: var(--space-3);
		margin-bottom: var(--space-3);
	}
	.tabs {
		display: flex;
		gap: 0;
		border-bottom: 1px solid var(--border);
	}
	.tab {
		all: unset;
		cursor: pointer;
		padding: 8px 14px;
		border-bottom: 3px solid transparent;
		font-weight: 600;
		color: var(--muted);
	}
	.tab.on {
		color: var(--text);
		border-bottom-color: var(--primary);
	}
	.tab:focus-visible {
		outline: 2px solid var(--primary);
	}
	.lead {
		max-width: 760px;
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
		padding: 8px;
		border-bottom: 1px solid var(--border);
		vertical-align: top;
		overflow-wrap: anywhere;
	}
	.actions {
		white-space: nowrap;
	}
	.link {
		all: unset;
		cursor: pointer;
		color: var(--primary);
	}
	.link:hover,
	.link:focus-visible {
		text-decoration: underline;
	}
	.compose {
		display: grid;
		grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
		gap: var(--space-4);
		align-items: start;
	}
	@media (max-width: 1000px) {
		.compose {
			grid-template-columns: minmax(0, 1fr);
		}
	}
	.compose section {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	fieldset {
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		padding: var(--space-2) var(--space-3);
		max-height: 220px;
		overflow-y: auto;
	}
	legend {
		font-size: 0.88rem;
		color: var(--muted);
		padding: 0 4px;
	}
	.check {
		display: flex;
		align-items: center;
		gap: 6px;
		font-size: 0.9rem;
		padding: 2px 0;
	}
	.row {
		display: flex;
		gap: var(--space-3);
		flex-wrap: wrap;
		align-items: flex-end;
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
	.grow {
		flex: 1;
		min-width: 200px;
	}
	textarea {
		font-family: var(--font-mono, ui-monospace, monospace);
		font-size: 0.9rem;
		resize: vertical;
		width: 100%;
		box-sizing: border-box;
	}
	.toolbar {
		display: flex;
		gap: 4px;
		flex-wrap: wrap;
		align-items: center;
	}
	.sep {
		width: 1px;
		height: 22px;
		background: var(--border);
		margin: 0 4px;
	}
	iframe {
		width: 100%;
		height: 460px;
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		background: #f4f1ea;
	}
	.warn {
		background: var(--sn-accent-50);
		color: #3d2b00;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-control);
		margin: 0;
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
