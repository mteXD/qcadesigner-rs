#!/usr/bin/env python3
"""Build real upstream objects in an isolated, disposable source copy."""
import pathlib
import shutil
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[2]
UPSTREAM = ROOT / 'reference/QCADesigner-E/QCADesignerE/src'
SOURCES = '''fileio.c fileio_helpers.c custom_widgets.c simulation.c simulation_data.c bistable_simulation.c design.c exp_array.c objects/object_helpers.c hsl2rgb.c generic_utils.c vector_table.c objects/QCADCell.c objects/QCADCompoundDO.c objects/QCADDesignObject.c objects/QCADDOContainer.c objects/QCADLabel.c objects/QCADLayer.c objects/QCADRuler.c objects/QCADStretchyObject.c objects/QCADSubstrate.c'''.split()

def replace_once(text, old, new):
    if text.count(old) != 1:
        raise RuntimeError(f'upstream patch drift: expected exactly one {old!r}')
    return text.replace(old, new, 1)

def build(directory, mode, log=None):
    directory = pathlib.Path(directory).resolve()
    if mode not in ('legacy', 'corrected'):
        raise ValueError(mode)
    if directory.is_relative_to(UPSTREAM.parents[1]) or UPSTREAM.is_relative_to(directory / mode):
        raise ValueError('build directory must not overlap upstream')
    src = directory / mode / 'src'
    if src.exists():
        shutil.rmtree(src)
    shutil.copytree(UPSTREAM, src)
    engine = src / 'bistable_simulation.c'
    text = replace_once(engine.read_text(), '  //if (options->randomize_cells)\n  // for each layer ...', '  if (options->randomize_cells)\n  // for each layer ...')
    if mode == 'corrected':
        text = replace_once(text, 'stable = (fabs (new_polarization - old_polarization) <= tolerance) ;', 'stable = stable && (fabs (new_polarization - old_polarization) <= tolerance) ;')
    elif mode != 'legacy':
        raise ValueError(mode)
    engine.write_text(text)
    flags = subprocess.check_output(['pkg-config', '--cflags', '--libs', 'glib-2.0', 'gobject-2.0'], text=True).split()
    objects = []
    for name in SOURCES + [str(ROOT / 'tools/reference/runner.c')]:
        obj = directory / mode / (pathlib.Path(name).stem + '.o')
        subprocess.run(['cc', '-std=gnu99', '-O2', '-ffunction-sections', '-fdata-sections', '-DSTDIO_FILEIO', '-I' + str(src), *flags, '-c', str(src / name), '-o', str(obj)], check=True, stdout=log, stderr=log)
        objects.append(str(obj))
    binary = directory / mode / 'runner'
    subprocess.run(['cc', '-Wl,--gc-sections', *objects, *flags, '-lm', '-o', str(binary)], check=True, stdout=log, stderr=log)
    return binary

if __name__ == '__main__':
    print(build(sys.argv[1], sys.argv[2]))
