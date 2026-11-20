// What a registered project says about itself in the switcher (UI-SPEC §16.1).

import type { ProjectInfo } from "../../api/generated";
import { engineLabel } from "../asset/present";

/**
 * "Unity 6" — the engine and the release its editor belongs to, as the top bar's chip says it.
 * Without a reported version it is the engine alone; Unity is the only engine a project can be
 * registered for (`ProjectRef.engine`).
 */
export const editorLabel = (project: Pick<ProjectInfo, "unity_version">): string => engineLabel("unity", project.unity_version);
