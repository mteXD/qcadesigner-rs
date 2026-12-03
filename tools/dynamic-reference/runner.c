/* Headless deterministic fixture adapter. All numerical work uses pinned C objects. */
#include "coherence_vector.h"
#include "coherence_vector_energy.h"
#include "fileio.h"
#include "global_consts.h"
#include "objects/QCADLabel.h"
#include "objects/QCADRuler.h"
#include "objects/QCADSubstrate.h"
#include <locale.h>
extern coherence_OP coherence_options;
extern coherence_energy_OP coherence_energy_options;

int main(int argc, char **argv) {
    if (argc != 4 && argc != 5 && argc != 3) return 2;
    setlocale(LC_ALL, "C");
    g_type_class_ref(qcad_layer_get_type());
    g_type_class_ref(qcad_cell_get_type());
    g_type_class_ref(qcad_label_get_type());
    g_type_class_ref(qcad_substrate_get_type());
    g_type_class_ref(qcad_ruler_get_type());
    if (argc == 3) {
        SIMULATION_OUTPUT *graph = open_simulation_output_file(argv[1]);
        if (!graph || !graph->sim_data) return 6;
        printf("%d samples, %d traces\n", graph->sim_data->number_samples, graph->sim_data->number_of_traces);
        create_simulation_output_file(argv[2], graph);
        return 0;
    }
    DESIGN *design = NULL;
    if (!open_project_file(argv[1], &design) || !design) return 3;
    simulation_data *data;
    VectorTable *vectors = NULL;
    int mode = EXHAUSTIVE_VERIFICATION;
    if (argc == 5) {
        vectors = VectorTable_new();
        VectorTable_fill(vectors, design);
        vectors->pszFName = g_strdup(argv[4]);
        if (VectorTable_load(vectors) != VTL_OK) return 7;
        mode = VECTOR_TABLE;
    }
    int algorithm = strcmp(argv[3], "euler") == 0 ? EULER_METHOD : RUNGE_KUTTA;
    if (strcmp(argv[2], "energy") == 0) {
        coherence_energy_OP opts = coherence_energy_options;
        opts.randomize_cells = FALSE;
        opts.algorithm = algorithm;
        opts.duration = 2.4e-13;
        opts.clock_period = opts.input_period = 4e-14;
        opts.t_slope_ramp = 1e-14;
        /* Set coordinates only for the targeted dissipation fixture. */
        if (getenv("QCA_REFERENCE_TRACE")) {
            opts.diss_trace_cood_x = 20;
            opts.diss_trace_cood_y = 0;
        }
        data = run_coherence_energy_simulation(mode, design, &opts, vectors);
    } else {
        coherence_OP opts = coherence_options;
        opts.randomize_cells = FALSE;
        opts.algorithm = algorithm;
        opts.duration = 2.4e-13;
        data = run_coherence_simulation(mode, design, &opts, vectors);
    }
    if (!data || data->number_samples != 2400) return 4;
    printf("sample");
    for (int t = 0; t < design->bus_layout->inputs->icUsed + design->bus_layout->outputs->icUsed; t++) printf(",%s", data->trace[t].data_labels);
    puts(",clock0,clock1,clock2,clock3");
    for (int s = 0; s < data->number_samples; s++) {
        printf("%d", s);
        for (int t = 0; t < design->bus_layout->inputs->icUsed + design->bus_layout->outputs->icUsed; t++) printf(",%.17g", data->trace[t].data[s]);
        for (int k = 0; k < 4; k++) printf(",%.17g", data->clock_data[k].data[s]);
        putchar('\n');
    }
    return 0;
}
