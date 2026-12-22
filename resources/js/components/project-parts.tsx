import { usePage } from '@inertiajs/react';
import { StatusLabel } from '@/components/status-label';
import { type ProjectStatus, statusLabel, type Word, WORDS } from '@/lib/projects';
import type { SharedProps } from '@/types';

const standard: Word = WORDS[0] ?? { one: 'Project', many: 'Projects' };

/** What the company calls its Projects (W6.2, D-164). */
export function useProjectWord(): Word {
    return usePage<SharedProps>().props.auth.company?.projects ?? standard;
}

const tones = { active: 'ok', on_hold: 'warn', closed: 'neutral' } as const;

export function ProjectStatusLabel({ status }: { status: ProjectStatus }) {
    return <StatusLabel tone={tones[status]}>{statusLabel(status)}</StatusLabel>;
}
