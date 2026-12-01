<script lang="ts">
	// Närvaros kort på enhetens översikt: genväg till närvaron för avdelningen, och "att göra" för kåren.
	import { api, fmtWhen, type AttendanceSummary, type Body } from '#lib/api/client.ts';
	import { bodyHref } from '#lib/bodies.ts';

	let { body }: { body: Body } = $props();

	let attendance = $state<AttendanceSummary | null>(null);
	$effect(() => {
		const id = body.id;
		attendance = null;
		if (!body.permissions.includes('attendance_read') || !['troop', 'group'].includes(body.kind)) return;
		let current = true;
		api.attendanceSummary(id)
			.then((s) => {
				if (current) attendance = s;
			})
			.catch(() => (attendance = null));
		return () => (current = false);
	});
	const troopAttendance = $derived(body.kind === 'troop' ? attendance?.troops[0] : undefined);
	const missingAttendance = $derived(attendance?.troops.reduce((s, t) => s + t.missing_attendance, 0) ?? 0);
</script>

{#if troopAttendance}
	{@const t = troopAttendance}
	<section class="card attendance">
		<div>
			<h2>Närvaro {attendance?.term}</h2>
			<p class="muted">
				{t.held} av {t.planned} möten genomförda{t.attendance_pct != null ? ` · snittnärvaro ${Math.round(t.attendance_pct * 100)} %` : ''}
			</p>
		</div>
		<div class="att-actions">
			{#if t.last_meeting_id && t.last_meeting && t.last_meeting_recorded === 0}
				<a class="btn primary" href={`${bodyHref(body, 'narvaro')}/${t.last_meeting_id}`}>✅ Registrera närvaro – {fmtWhen(t.last_meeting)}</a>
			{:else if t.next_meeting_id && t.next_meeting}
				<a class="btn primary" href={`${bodyHref(body, 'narvaro')}/${t.next_meeting_id}`}>✅ Nästa möte – {fmtWhen(t.next_meeting)}</a>
			{/if}
			<a class="btn" href={bodyHref(body, 'narvaro')}>Närvarolista</a>
		</div>
	</section>
{:else if attendance && missingAttendance > 0}
	<section class="card attendance">
		<div>
			<h2>Att göra</h2>
			<p><span class="badge red">{missingAttendance} {missingAttendance === 1 ? 'möte saknar' : 'möten saknar'} närvaro</span> i kårens avdelningar {attendance.term}.</p>
		</div>
		<div class="att-actions"><a class="btn" href={bodyHref(body, 'narvaro')}>Visa närvaro</a></div>
	</section>
{/if}

<style>
	.attendance {
		display: flex;
		justify-content: space-between;
		align-items: center;
		gap: var(--space-3);
		flex-wrap: wrap;
		margin-bottom: var(--space-5);
	}
	.attendance h2,
	.attendance p {
		margin: 0 0 4px;
	}
	.att-actions {
		display: flex;
		gap: var(--space-2);
		flex-wrap: wrap;
	}
</style>
