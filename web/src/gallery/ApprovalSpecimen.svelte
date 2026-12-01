<script lang="ts">
  import ApprovalDialog from "../features/jobs/ApprovalDialog.svelte";
  import { APPROVAL_PREVIEW } from "../fixtures/approval";
  import LibrarySpecimen from "./LibrarySpecimen.svelte";

  /*
   * The agent approval prompt over the Library (UI-SPEC §11.6b; R9) — what the gate measures
   * against the contract state `approval` (`gallery.html#approval`): the prototype's waiting
   * `write_tags`, as `approval_preview` answers it (fixtures/approval).
   */
</script>

<LibrarySpecimen />
<ApprovalDialog open={true} preview={APPROVAL_PREVIEW} />
