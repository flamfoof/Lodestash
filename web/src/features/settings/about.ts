import type { AppInfo, AppPlace } from "../../api/generated";

/**
 * How many daily log files each binary keeps — `lodestash-log`'s `KEEP_FILES`, the one home of
 * the number (`crates/lodestash-log/src/lib.rs`); said here only as the Logs row's title.
 */
export const LOG_DAYS = 7;

/** ABOUT's line under the version: the build when it is known, the API, the catalog's schema. */
export function versionLine(info: AppInfo): string {
  return [info.build ? `build ${info.build}` : null, `API ${info.api}`, info.schema != null ? `catalog schema ${info.schema}` : null].filter((p): p is string => p !== null).join(" · ");
}

/** One data folder's row: its title, its path (mono) or why there is none, and why Open folder cannot act. */
export type AboutFolder = { place: AppPlace; title: string; line: string; mono: boolean; unavailable: string | undefined };

const TITLES: Record<string, string> = { catalog: "Catalog", config: "Config", models: "Models", logs: `Logs · the last ${LOG_DAYS} days` };
const NONE: Record<string, string> = {
  models: "this profile has no models folder",
  logs: "this process keeps no log file — its profile is a LODESTASH_* override",
};

/** ABOUT's folder rows, in `app_info`'s order (catalog, config, models, logs). */
export function aboutFolders(info: AppInfo): AboutFolder[] {
  return info.folders.map((f) => {
    const title = TITLES[f.place] ?? f.place;
    if (f.path == null) return { place: f.place, title, line: NONE[f.place] ?? "this profile has none", mono: false, unavailable: "There is no such folder on this profile" };
    return { place: f.place, title, line: f.path, mono: true, unavailable: f.exists ? undefined : "Not created yet — nothing has been kept there" };
  });
}
