import { api } from "./api";
import { openTaxNoticeFile } from "./nav.svelte";

const CANDIDATE = /\.(pdf|jpe?g|png|tiff?|webp)$/i;

/**
 * Takes the tax notices (avis d'impôt) out of a batch of files and sends the
 * first one to « Mon impôt », where it is read and checked before saving.
 * Returns the other files. Used by the imports that receive any kind of
 * document (statements, payslips).
 */
export async function routeTaxNotices(files: File[]): Promise<{ rest: File[]; notice: File | null }> {
  const rest: File[] = [];
  let notice: File | null = null;
  for (const f of files) {
    if (!notice && CANDIDATE.test(f.name)) {
      const bytes = Array.from(new Uint8Array(await f.arrayBuffer()));
      if (await api.isTaxNotice(f.name, bytes).catch(() => false)) {
        notice = f;
        continue;
      }
    }
    rest.push(f);
  }
  if (notice) openTaxNoticeFile(notice);
  return { rest, notice };
}
