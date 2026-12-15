import {
  listPendingCrashLogs,
  readCrashLog,
  deleteCrashLog,
  type CrashReport,
} from './crashHandler';
import { crashlogBaseUrl } from './crashlogEndpoint';
import { getLocalNoteStoreSync } from '$lib/localNoteStore';

/** A scrubbed report and the file it came from. */
export interface PendingCrashReport {
  filename: string;
  report: CrashReport;
}

let lastSendError: string | null = null;

export function getLastSendError(): string | null {
  return lastSendError;
}

async function post(
  url: string,
  data: unknown,
): Promise<{ ok: boolean; status: number; bodyText?: string }> {
  const res = await fetch(url, {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  });
  let bodyText: string | undefined;
  if (!res.ok) {
    try {
      bodyText = (await res.text()).slice(0, 300);
    } catch {
      /* ignore */
    }
  }
  return { ok: res.ok, status: res.status, bodyText };
}

async function sendCrashReport(body: Record<string, unknown>): Promise<boolean> {
  try {
    const res = await post(`${crashlogBaseUrl()}/api/crash`, body);
    if (!res.ok) lastSendError = `HTTP ${res.status}${res.bodyText ? `: ${res.bodyText}` : ''}`;
    return res.ok;
  } catch (e) {
    lastSendError = `network: ${(e as Error)?.message ?? String(e)}`;
    return false;
  }
}

/** A sent report's file goes. A file that will not delete is only offered
 * again next launch, never worth a rejection. */
async function deleteSentReport(filename: string): Promise<void> {
  await deleteCrashLog(filename).catch((error) =>
    console.warn(`Failed to delete sent crash report ${filename}:`, error),
  );
}

/**
 * Sends exactly the reports `loadPendingReports` returned — what the dialog
 * showed — with the user's description added as typed, and deletes the file
 * of each one sent. Never rejects.
 */
export async function sendPendingReports(
  pending: PendingCrashReport[],
  userDescription?: string,
): Promise<{ sent: number; failed: number }> {
  lastSendError = null;
  let sent = 0;
  let failed = 0;

  if (pending.length === 0) return { sent, failed };

  const bodies = pending.map(({ report }): Record<string, unknown> => {
    const body: Record<string, unknown> = { ...report };
    if (userDescription) body.user_description = userDescription;
    return body;
  });

  try {
    const res = await post(`${crashlogBaseUrl()}/api/crashes`, { crashes: bodies });
    if (res.ok) {
      for (const { filename } of pending) await deleteSentReport(filename);
      return { sent: pending.length, failed: 0 };
    }
    lastSendError = `batch HTTP ${res.status}${res.bodyText ? `: ${res.bodyText}` : ''}`;
  } catch (e) {
    lastSendError = `batch network: ${(e as Error)?.message ?? String(e)}`;
  }

  for (const [index, { filename }] of pending.entries()) {
    if (await sendCrashReport(bodies[index])) {
      await deleteSentReport(filename);
      sent++;
    } else {
      failed++;
    }
  }

  return { sent, failed };
}

export async function discardAllPendingReports(): Promise<void> {
  const filenames = await listPendingCrashLogs();
  for (const filename of filenames) {
    await deleteCrashLog(filename);
  }
}

/**
 * THE read point for pending crash reports: each one scrubbed of user data
 * before anything can show or send it. A report the scrubber returns nothing
 * for, or that cannot be read or scrubbed (the vault cannot be resolved), is
 * skipped and its file stays for a later launch. Never rejects.
 */
export async function loadPendingReports(): Promise<PendingCrashReport[]> {
  const filenames = await listPendingCrashLogs();
  const pending: PendingCrashReport[] = [];
  for (const filename of filenames) {
    try {
      const reportJson = await readCrashLog(filename);
      if (reportJson === null) continue;
      const scrubbed = await getLocalNoteStoreSync().scrubCrashReport(filename, reportJson);
      if (scrubbed !== null) pending.push({ filename, report: JSON.parse(scrubbed) });
    } catch (error) {
      console.warn(`Skipped crash report ${filename}:`, error);
    }
  }
  return pending;
}
