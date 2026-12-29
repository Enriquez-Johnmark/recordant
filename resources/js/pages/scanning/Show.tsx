// How to scan paper (W3.9, D-195). The steps use the words of the makers' own
// help pages, read on 27 December 2026; when a phone or a computer changes
// them, change them here. It names no make of scanner, and says of none that
// we tried it: docs/planning/SCANNER-TEST-RECORD.md has what was tried.
import { Head, Link } from '@inertiajs/react';
import type { ReactNode } from 'react';
import CompanyLayout from '@/layouts/CompanyLayout';

export default function Show() {
    return (
        <CompanyLayout>
            <Head title="How to scan paper" />

            <h1 className="text-2xl font-semibold tracking-tight">How to scan paper</h1>
            <p className="mt-1 max-w-prose text-sm text-muted-foreground">
                Any scanner or phone that saves a PDF works with Recordant.
            </p>

            <div className="mt-8 divide-y rounded-lg border bg-card text-sm">
                <Part title="Every scan">
                    <ul className="list-disc space-y-1.5 pl-5">
                        <li>Save it as a PDF. A photo or a TIFF works too, but a Bitmap (BMP) is refused.</li>
                        <li>Make one file for each Document, with all its pages in it, or scan many papers at once as below.</li>
                        <li>On a scanner, choose 300 dpi. Use colour when there are stamps or coloured ink, and grey for the rest.</li>
                        <li>Look at every page before you put the paper away: straight, sharp and none missing.</li>
                    </ul>
                </Part>
                <Part title="Many papers at once">
                    <Steps>
                        <li><a href="/scanning/separator-sheet" className="text-primary underline underline-offset-4">Download the separator sheet</a> and print one for each gap between two papers. Use them again.</li>
                        <li>Put a sheet between two papers and scan them all together, into one PDF.</li>
                        <li>Upload it and choose <b>Check the split</b> in the Inbox. Recordant splits it where the sheets are.</li>
                    </Steps>
                    <p className="mt-3 text-muted-foreground">
                        Without sheets, it looks for empty pages instead. You can also choose the pages yourself.
                    </p>
                </Part>
                <Part title="With your phone, in Recordant">
                    <Steps>
                        <li>Open <a href="/scan" className="text-primary underline underline-offset-4">Scan paper</a> on the phone and photograph each page.</li>
                        <li>Choose <b>Send</b>. The pages become one PDF in your Inbox.</li>
                    </Steps>
                    <p className="mt-3 text-muted-foreground">
                        After you opened it once, it also works without a connection. Your scans stay on the phone and are sent the next time you open Recordant with one.
                    </p>
                    <p className="mt-3 text-muted-foreground">
                        Put Recordant on the home screen, and it opens like an app. On an iPhone, tap <b>Share</b> in Safari, then <b>Add to Home Screen</b>, and leave <b>Open as Web App</b> on. On Android, tap <b>More</b> (three dots) in Chrome, then <b>Install and create shortcut</b>, then <b>Install</b>. Then open Scan paper from there once.
                    </p>
                </Part>
                <Part title="iPhone or iPad">
                    <Steps>
                        <li>Open the <b>Files</b> app, tap the <b>More</b> button (three dots), then <b>Scan Documents</b>.</li>
                        <li>Photograph each page and tap <b>Keep Scan</b>. After the last one, tap <b>Done</b>.</li>
                        <li>Choose where to keep it and tap <b>Save</b>.</li>
                    </Steps>
                </Part>
                <Part title="Android phone">
                    <Steps>
                        <li>Open <b>Files by Google</b> and tap <b>Scan</b>.</li>
                        <li>Photograph the page. Tap <b>Add</b> for the next one.</li>
                        <li>Tap <b>Done</b>. The PDF is under <b>Documents</b>, in <b>Scanned</b>.</li>
                    </Steps>
                    <p className="mt-3 text-muted-foreground">
                        No Files by Google? The <b>Camera</b> button in Google Drive scans too. It keeps the file in your Google Drive, not only on the phone.
                    </p>
                </Part>
                <Part title="Scanner with Windows">
                    <p>Use the program that came with the scanner, and choose PDF.</p>
                    <p className="mt-3 text-muted-foreground">
                        The <b>Scan</b> app of Windows itself saves no PDF. If you use it, choose TIFF or JPEG as the file type.
                    </p>
                </Part>
                <Part title="Scanner with a Mac">
                    <Steps>
                        <li>Open <b>System Settings</b>, then <b>Printers &amp; Scanners</b>. Choose the scanner and click <b>Open Scanner</b>.</li>
                        <li>Click <b>Show Details</b> and choose PDF as the <b>Format</b>. For more than one page, choose to combine them into a single file.</li>
                        <li>Click <b>Scan</b>.</li>
                    </Steps>
                </Part>
                <Part title="Then, in Recordant">
                    <Steps>
                        <li>
                            Open the <Link href="/inbox" className="text-primary underline underline-offset-4">Inbox</Link>, choose <b>Upload files</b> and pick the scan.
                        </li>
                        <li>When it says Ready, open it and file it.</li>
                        <li>Delete the copy on the phone or computer, so that it is only in Recordant.</li>
                    </Steps>
                </Part>
            </div>
        </CompanyLayout>
    );
}

function Part({ title, children }: { title: string; children: ReactNode }) {
    return (
        <section className="grid gap-x-8 gap-y-3 p-5 md:grid-cols-[13rem_minmax(0,1fr)]">
            <h2 className="text-base font-semibold">{title}</h2>
            <div className="max-w-prose [&_b]:font-medium">{children}</div>
        </section>
    );
}

function Steps({ children }: { children: ReactNode }) {
    return <ol className="list-decimal space-y-1.5 pl-5">{children}</ol>;
}
