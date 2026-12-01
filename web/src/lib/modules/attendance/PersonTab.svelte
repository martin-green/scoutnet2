<script lang="ts">
	// Fliken Närvaro i personkortet och på Min profil. Kärnan visar fliken när modulen är på för
	// personens enhet och den inloggade får se närvaron (eller är personen själv).
	import { ApiError, attendanceLabels, fmtShort, meetingKindLabels, type AttendanceStatus } from '#lib/api/client.ts';
	import { bodyHref } from '#lib/bodies.ts';
	import { personAttendance, type PersonAttendance } from './api.ts';

	let { personId }: { personId: string; tab: string } = $props();

	let term = $state<number | undefined>(undefined);
	let data = $state<PersonAttendance | null>(null);
	let error = $state<string | null>(null);

	$effect(() => {
		const id = personId;
		const t = term;
		let current = true;
		error = null;
		personAttendance(id, t)
			.then((d) => {
				if (current) data = d;
			})
			.catch((e) => {
				if (current) error = e instanceof ApiError && e.status === 403 ? 'Du får inte se närvaron.' : String(e);
			});
		return () => (current = false);
	});

	const past = $derived(data?.meetings.filter((m) => m.is_past) ?? []);
	const upcoming = $derived(data?.meetings.filter((m) => !m.is_past) ?? []);
	const pct = $derived(data && data.recorded > 0 ? Math.round((data.present / data.recorded) * 100) : null);
</script>

<section>
	<div class="termbar">
		<button class="btn ghost" onclick={() => data && (term = data.previous_term)} aria-label="Föregående termin">‹</button>
		<h3>Närvaro {data?.term ?? ''}</h3>
		<button class="btn ghost" onclick={() => data && (term = data.next_term)} aria-label="Nästa termin">›</button>
	</div>
	{#if error}
		<p class="muted">{error}</p>
	{:else if !data}
		<p class="muted">Laddar…</p>
	{:else if data.meetings.length === 0}
		<p class="muted">Inga möten den här terminen.</p>
	{:else}
		<p>
			{#if pct !== null}
				<strong>{data.present}</strong> av {data.recorded} sammankomster ({pct} %)
			{:else}
				<span class="muted">Ingen närvaro registrerad ännu.</span>
			{/if}
		</p>
		<ul class="meetings">
			{#each [...past].reverse() as m (m.id)}
				{@const st = m.status ? attendanceLabels[m.status as AttendanceStatus] : null}
				<li>
					<span class="date">{fmtShort(m.date)}</span>
					<span class="what">
						<a href={`${bodyHref(m.troop, 'narvaro')}/${m.id}`}>{m.name}</a>
						<span class="muted small">{m.kind !== 'meeting' ? `${meetingKindLabels[m.kind]} · ` : ''}{m.troop.name}</span>
					</span>
					{#if st}<span class="badge {st.tone}">{st.label}</span>{:else}<span class="badge">Ej registrerad</span>{/if}
				</li>
			{/each}
		</ul>
		{#if upcoming.length > 0}
			<details>
				<summary>{upcoming.length} kommande {upcoming.length === 1 ? 'möte' : 'möten'}</summary>
				<ul class="meetings">
					{#each upcoming as m (m.id)}
						<li>
							<span class="date">{fmtShort(m.date)} {m.time}</span>
							<span class="what">{m.name} <span class="muted small">{m.troop.name}</span></span>
						</li>
					{/each}
				</ul>
			</details>
		{/if}
	{/if}
</section>

<style>
	.termbar {
		display: flex;
		align-items: center;
		gap: var(--space-2);
	}
	.termbar h3 {
		margin: 0;
		min-width: 9em;
		text-align: center;
	}
	.meetings {
		list-style: none;
		padding: 0;
		margin: var(--space-2) 0 0;
		display: grid;
		gap: 6px;
	}
	.meetings li {
		display: grid;
		grid-template-columns: 5.5em 1fr auto;
		gap: var(--space-2);
		align-items: baseline;
	}
	.what {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.date {
		font-variant-numeric: tabular-nums;
		color: var(--muted);
	}
	details {
		margin-top: var(--space-3);
	}
	summary {
		cursor: pointer;
		color: var(--primary);
	}
</style>
