// The sprite's mark for a media type's tone — what stands in for a picture where there is none.

import type { IconName } from "./icons.generated";
import type { TypeTone } from "./TypeMark.svelte";

const ICON: Record<TypeTone, IconName> = {
  model: "type-model",
  sound: "type-sound",
  image: "type-image",
  texture: "type-texture",
  material: "type-material",
  sprite: "type-sprite",
  font: "type-font",
};

export const typeIcon = (tone: TypeTone): IconName => ICON[tone];
