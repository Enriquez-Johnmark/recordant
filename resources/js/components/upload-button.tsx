import { router } from '@inertiajs/react';
import { Upload } from 'lucide-react';
import { useRef, useState } from 'react';
import { toast } from 'sonner';
import { Button } from '@/components/ui/button';
import { Progress } from '@/components/ui/progress';
import { uploadFile, type UploadProgress } from '@/lib/uploader';

type Job = { name: string; progress: UploadProgress | null; error?: string };

export function UploadButton() {
    const input = useRef<HTMLInputElement>(null);
    const [jobs, setJobs] = useState<Record<string, Job>>({});

    async function start(files: FileList | null) {
        if (!files) return;
        await Promise.all(
            [...files].map(async (file) => {
                const key = `${file.name}:${file.size}:${file.lastModified}`;
                const controller = new AbortController();
                setJobs((current) => ({ ...current, [key]: { name: file.name, progress: current[key]?.progress ?? null } }));
                try {
                    // Keep a failure visible even if parts still in flight report progress.
                    await uploadFile(file, (progress) => setJobs((current) => ({ ...current, [key]: { ...current[key], name: file.name, progress } satisfies Job })), controller.signal);
                    setJobs(({ [key]: _, ...rest }) => rest);
                    router.reload({ only: ['items', 'waiting', 'selected'] });
                } catch (error) {
                    const message = error instanceof Error ? error.message : 'The upload failed.';
                    setJobs((current) => ({ ...current, [key]: { name: file.name, progress: null, ...current[key], error: message } }));
                    toast.error(`${file.name}: ${message} Choose the file again to resume.`);
                }
            }),
        );
        if (input.current) input.current.value = '';
    }

    return (
        <div className="space-y-2">
            <input ref={input} type="file" multiple hidden onChange={(e) => start(e.target.files)} data-testid="upload-input" />
            <Button onClick={() => input.current?.click()}>
                <Upload /> Upload files
            </Button>
            {Object.entries(jobs).map(([key, job]) => {
                const percent = job.progress ? Math.round((job.progress.loaded / Math.max(job.progress.total, 1)) * 100) : 0;
                return (
                    <div key={key} className="w-64 space-y-1 text-xs" aria-live="polite">
                        <div className="flex justify-between gap-2">
                            <span className="truncate">{job.name}</span>
                            <span className="text-muted-foreground">
                                {job.error ? `Paused · ${percent}%` : job.progress?.resumed ? `Resumed · ${percent}%` : `${percent}%`}
                            </span>
                        </div>
                        <Progress value={percent} aria-label={`Uploading ${job.name}`} />
                    </div>
                );
            })}
        </div>
    );
}
