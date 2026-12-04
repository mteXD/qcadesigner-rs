/* Headless adapter: parsing and numerical computation remain upstream. */
#include <locale.h>
#include <math.h>
#include "fileio.h"
#include "bistable_simulation.h"
#include "global_consts.h"
#include "vector_table.h"
#include "objects/QCADLayer.h"
#include "objects/QCADLabel.h"
#include "objects/QCADSubstrate.h"
#include "objects/QCADRuler.h"
extern bistable_OP bistable_options;
int main(int argc, char **argv) {
  DESIGN *design = NULL;
  if (argc != 5 && argc != 6) { fprintf(stderr, "usage: runner circuit.qca options seed output.csv [vectors.vt]\n"); return 2; }
  setlocale(LC_ALL, "C");
  g_type_class_ref(qcad_layer_get_type());
  g_type_class_ref(qcad_cell_get_type());
  g_type_class_ref(qcad_label_get_type());
  g_type_class_ref(qcad_substrate_get_type());
  g_type_class_ref(qcad_ruler_get_type());
  srand((unsigned)strtoul(argv[3], NULL, 10));
  if (!open_project_file(argv[1], &design) || !design) return 3;
  bistable_OP *options = open_bistable_options_file(argv[2]);
  if (!options || options->randomize_cells || options->animate_simulation || options->number_of_samples < 1) return 4;
  VectorTable *vectors = NULL;
  int mode = EXHAUSTIVE_VERIFICATION;
  if (argc == 6) {
    vectors = VectorTable_new();
    VectorTable_fill(vectors, design);
    vectors->pszFName = g_strdup(argv[5]);
    if (VectorTable_load(vectors) != VTL_OK) return 9;
    mode = VECTOR_TABLE;
  }
  simulation_data *data = run_bistable_simulation(mode, design, options, vectors);
  if (!data || data->number_samples != options->number_of_samples) return 5;
  FILE *out = fopen(argv[4], "w");
  if (!out) return 6;
  fprintf(out, "sample");
  for (int t = 0; t < data->number_of_traces; t++) fprintf(out, ",%s", data->trace[t].data_labels);
  for (int k = 0; k < 4; k++) fprintf(out, ",clock%d", k);
  fputc('\n', out);
  for (int s = 0; s < data->number_samples; s++) {
    fprintf(out, "%d", s);
    for (int t = 0; t < data->number_of_traces; t++) {
      if (!isfinite(data->trace[t].data[s])) return 7;
      fprintf(out, ",%.17g", data->trace[t].data[s]);
    }
    for (int k = 0; k < 4; k++) fprintf(out, ",%.17g", data->clock_data[k].data[s]);
    fputc('\n', out);
  }
  return fclose(out) ? 8 : 0;
}
