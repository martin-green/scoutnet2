<script lang="ts">
	// Ett arrangemang med anmälan för den inloggade och barnen, pass och avbokningsregler.
	import { ApiError } from '#lib/api/client.ts';
	import { cancel, kindLabels, kr, register, statusLabels, when, type ActivityDetail } from './api.ts';

	let { detail = $bindable(), onclose }: { detail: ActivityDetail; onclose: () => void } = $props();

	let food = $state('');
	let sessions = $state<string[]>([]);
	let error = $state<string | null>(null);
	let busy = $state(false);

	async function act(f: () => Promise<ActivityDetail>) {
		busy = true;
		error = null;
		try {
			detail = await f();
		} catch (e) {
			error = e instanceof ApiError ? (e.problem?.detail ?? e.message) : String(e);
		} finally {
			busy = false;
		}
	}
	const statusOf = (person: string) => detail.mine.find((m) => m.person_id === person && m.status !== 'cancelled');
</script>

<article class="detail">
	<header>
		<div>
			<p class="muted small">{kindLabels[detail.kind]} · {detail.organizer.context}</p>
			<h3>{detail.name}</h3>
		</div>
		<button class="btn ghost small" onclick={onclose} aria-label="Stäng">✕</button>
	</header>
	<p><strong>{when(detail.starts_at, detail.ends_at)}</strong>{#if detail.location} · {detail.location}{/if} · {kr(detail.fee_ore)}</p>
	{#if detail.description}<p>{detail.description}</p>{/if}
	<p class="small">
		{#if detail.capacity}{detail.registered} av {detail.capacity} platser tagna{#if detail.waitlist} · {detail.waitlist} på väntelistan{/if}{:else}{detail.registered} anmälda{/if}
		{#if detail.is_open} · anmälan stänger {new Date(detail.closes_at).toLocaleDateString('sv-SE')}{:else if !detail.is_past} · anmälan är stängd{/if}
	</p>
	{#if detail.cancellation.length}
		<p class="small muted">Avanmälan: {detail.cancellation.join('. ')}. Innan dess är avanmälan kostnadsfri.</p>
	{/if}
	{#if detail.sessions.length}
		<fieldset>
			<legend>Välj pass</legend>
			{#each detail.sessions as s (s.id)}
				{@const full = s.capacity != null && s.taken >= s.capacity}
				<label class="check">
					<input type="checkbox" value={s.id} bind:group={sessions} disabled={full} />
					{s.name} <span class="muted small">{when(s.starts_at, s.ends_at)}{s.leader ? ` · ${s.leader}` : ''}{s.capacity ? ` · ${s.taken}/${s.capacity}` : ''}{full ? ' · fullt' : ''}</span>
				</label>
			{/each}
		</fieldset>
	{/if}
	{#if detail.is_open}
		<label class="field">Specialkost och allergier (syns bara för arrangören)<input class="input" bind:value={food} maxlength="300" /></label>
	{/if}
	<ul class="people">
		{#each detail.can_register as p (p.person_id)}
			{@const st = statusOf(p.person_id)}
			<li>
				<span>{p.name}{#if !p.in_target} <span class="muted small">(arrangemanget riktar sig till andra)</span>{/if}</span>
				{#if st}
					<span class="badge {statusLabels[st.status].tone}">{statusLabels[st.status].label}{st.waitlist_position ? ` (plats ${st.waitlist_position})` : ''}</span>
					{#if !detail.is_past}
						<button class="btn small ghost" disabled={busy} onclick={() => confirm(`Avanmäl ${p.name}?`) && act(() => cancel(detail.id, p.person_id))}>Avanmäl</button>
					{/if}
				{:else if detail.is_open}
					<button class="btn small primary" disabled={busy} onclick={() => act(() => register(detail.id, p.person_id, food, sessions))}>
						{detail.places_left === 0 ? 'Ställ på väntelista' : 'Anmäl'}
					</button>
				{/if}
			</li>
		{/each}
	</ul>
	{#if error}<p class="error" role="alert">{error}</p>{/if}
</article>

<style>
	.detail {
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	header {
		display: flex;
		justify-content: space-between;
		gap: var(--space-2);
	}
	h3 {
		margin: 0;
	}
	p {
		margin: 0;
	}
	fieldset {
		border: 1px solid var(--border);
		border-radius: var(--radius-control);
		padding: var(--space-2) var(--space-3);
	}
	legend {
		font-size: 0.88rem;
		color: var(--muted);
	}
	.check {
		display: flex;
		gap: 6px;
		align-items: baseline;
		padding: 2px 0;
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
	.people {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	.people li {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		justify-content: space-between;
		flex-wrap: wrap;
		padding: 6px 0;
		border-bottom: 1px solid var(--border);
	}
	.error {
		color: var(--sn-red);
	}
	.small {
		font-size: 0.82rem;
	}
</style>
