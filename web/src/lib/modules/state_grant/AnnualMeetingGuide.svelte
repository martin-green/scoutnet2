<script lang="ts">
	// Årsmötet steg för steg (docs/moduler/statsbidrag.md, avsnitt 6): närvaro, mötesfunktionärer,
	// stadgar, val, verksamhetsredovisning, revision och beslut. Protokollet justeras med ScoutID.
	import { ApiError, fmtDateTime } from '#lib/api/client.ts';
	import { annualMeeting, protocolUrl, saveMeeting, signMeeting, type AnnualMeeting } from './api.ts';

	let { bodyKey, year }: { bodyKey: string; year: number } = $props();

	let m = $state<AnnualMeeting | null>(null);
	let error = $state<string | null>(null);
	let busy = $state(false);
	let saved = $state(false);

	$effect(() => {
		const k = bodyKey;
		const y = year;
		annualMeeting(k, y)
			.then((x) => (m = x))
			.catch((e) => (error = String(e)));
	});

	const message = (e: unknown) =>
		e instanceof ApiError && e.problem?.code === 'step_up_required'
			? 'Kräver färsk inloggning med ScoutID. Logga in igen och justera.'
			: e instanceof ApiError
				? (e.problem?.detail ?? e.message)
				: String(e);

	async function save() {
		if (!m) return;
		busy = true;
		error = null;
		try {
			m = await saveMeeting(bodyKey, {
				year,
				held_on: m.held_on,
				present: m.present,
				chair_id: m.chair_id ?? null,
				secretary_id: m.secretary_id ?? null,
				adjuster_ids: m.adjuster_ids,
				bylaws_accepted: m.bylaws_accepted,
				elections: m.elections,
				report: m.report,
				audit: m.audit,
				decisions: m.decisions
			});
			saved = true;
			setTimeout(() => (saved = false), 1500);
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	async function sign() {
		if (!m || !confirm('Justera protokollet? Det kan inte ändras efteråt.')) return;
		await save();
		busy = true;
		try {
			m = await signMeeting(bodyKey, year);
		} catch (e) {
			error = message(e);
		} finally {
			busy = false;
		}
	}

	const present = $derived(m ? m.members.filter((p) => m!.present.includes(p.id)) : []);
	function toggle(id: string) {
		if (!m) return;
		m.present = m.present.includes(id) ? m.present.filter((x) => x !== id) : [...m.present, id];
	}
	function elect(key: string, id: string) {
		if (!m) return;
		const e = { ...m.elections };
		if (id) e[key] = id;
		else delete e[key];
		m.elections = e;
	}
	function adjuster(i: number, id: string) {
		if (!m) return;
		const a = [...m.adjuster_ids];
		if (id) a[i] = id;
		else a.splice(i, 1);
		m.adjuster_ids = a.filter(Boolean);
	}
</script>

{#if error}<p class="error" role="alert">{error}</p>{/if}
{#if !m}
	<p class="muted">Laddar…</p>
{:else}
	{@const ro = !m.can_edit}
	<div class="guide">
		<header>
			<h2>Årsmöte {m.year} – {m.body_name}</h2>
			{#if m.status === 'signed'}<span class="badge green">Justerat</span>{:else if m.id}<span class="badge accent">Påbörjat</span>{/if}
		</header>
		<label class="field">Datum <input class="input" type="date" bind:value={m.held_on} disabled={ro} /></label>

		<section>
			<h3>1. Närvaro <span class="muted small">({m.present.length} närvarande)</span></h3>
			<div class="chips">
				{#each m.members as p (p.id)}
					<button class="chip" class:on={m.present.includes(p.id)} disabled={ro} onclick={() => toggle(p.id)} aria-pressed={m.present.includes(p.id)}>
						{p.name}{#if p.is_leader} <span class="muted">(ledare)</span>{/if}
					</button>
				{/each}
			</div>
		</section>

		<section>
			<h3>2. Mötesfunktionärer</h3>
			<div class="grid">
				<label class="field">Mötesordförande
					<select class="input" bind:value={m.chair_id} disabled={ro}><option value={null}>Välj…</option>{#each present as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>
				</label>
				<label class="field">Sekreterare
					<select class="input" bind:value={m.secretary_id} disabled={ro}><option value={null}>Välj…</option>{#each present as p (p.id)}<option value={p.id}>{p.name}</option>{/each}</select>
				</label>
				{#each [0, 1] as i (i)}
					<label class="field">Justerare {i + 1}
						<select class="input" value={m.adjuster_ids[i] ?? ''} disabled={ro} onchange={(e) => adjuster(i, e.currentTarget.value)}>
							<option value="">Välj…</option>{#each present as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
						</select>
					</label>
				{/each}
			</div>
		</section>

		<section>
			<h3>3. Stadgar</h3>
			<p class="bylaws">{m.bylaws}</p>
			<label class="check"><input type="checkbox" bind:checked={m.bylaws_accepted} disabled={ro} /> Årsmötet antar stadgan</label>
		</section>

		<section>
			<h3>4. Val</h3>
			<div class="grid">
				{#each [['leader', 'Ordförande (patrulledare)'], ['vice', 'Vice ordförande'], ['auditor', 'Revisor']] as [k, label] (k)}
					<label class="field">{label}
						<select class="input" value={m.elections[k] ?? ''} disabled={ro} onchange={(e) => elect(k, e.currentTarget.value)}>
							<option value="">Välj…</option>{#each m.members as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
						</select>
					</label>
				{/each}
			</div>
		</section>

		<section>
			<h3>5. Verksamhetsredovisning</h3>
			<textarea class="input" rows="3" bind:value={m.report} disabled={ro} aria-label="Verksamhetsredovisning"></textarea>
			<p class="muted small">Förifylld från terminens möten i Närvaro. Lägg gärna till vad ni har gjort.</p>
		</section>
		<section>
			<h3>6. Revisionsberättelse</h3>
			<textarea class="input" rows="2" bind:value={m.audit} disabled={ro} placeholder="Revisorn: har pengar och saker skötts bra? Föreslår du ansvarsfrihet?" aria-label="Revisionsberättelse"></textarea>
		</section>
		<section>
			<h3>7. Övriga beslut</h3>
			<textarea class="input" rows="2" bind:value={m.decisions} disabled={ro} aria-label="Övriga beslut"></textarea>
		</section>

		<div class="actions">
			{#if !ro}
				<button class="btn" disabled={busy} onclick={save}>{saved ? 'Sparat ✔' : 'Spara'}</button>
				<button class="btn primary" disabled={busy} onclick={sign}>Justera med ScoutID</button>
			{/if}
			{#if m.id}<a class="btn ghost" href={protocolUrl(bodyKey, year)} target="_blank" rel="noopener">Protokollet (PDF)</a>{/if}
		</div>
		{#each m.signatures as s (s.signed_at)}
			<p class="muted small">✔ Justerat {fmtDateTime(s.signed_at)} av {s.name} ({s.role}). SHA-256 <span class="mono">{s.hash.slice(0, 16)}…</span></p>
		{/each}
	</div>
{/if}

<style>
	.guide {
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	h2 {
		margin: 0;
	}
	h3 {
		margin: 0 0 var(--space-2);
		font-size: 1rem;
	}
	section {
		border-top: 1px solid var(--border);
		padding-top: var(--space-3);
	}
	.chips {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.chip {
		border: 1px solid var(--border);
		background: var(--surface);
		color: var(--text);
		border-radius: 999px;
		padding: 6px 12px;
		cursor: pointer;
		font: inherit;
		font-size: 0.9rem;
	}
	.chip.on {
		background: var(--sn-green);
		border-color: var(--sn-green);
		color: #fff;
	}
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
		gap: var(--space-3);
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
	.check {
		display: flex;
		gap: 6px;
		align-items: center;
	}
	textarea {
		width: 100%;
		box-sizing: border-box;
	}
	.bylaws {
		font-size: 0.88rem;
		background: var(--sn-gray-100);
		color: #1d2b30;
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-control);
	}
	.actions {
		display: flex;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
	.error {
		color: var(--sn-red);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
