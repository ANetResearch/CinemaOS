"""Sphinx configuration for the CinemaOS documentation."""

project = 'CinemaOS'
author = 'ANet Research'
copyright = '2026, ANet Research'
release = '0.1.0.dev0'
version = '0.1'

extensions = [
    'myst_parser',
    'sphinx.ext.autosectionlabel',
    'sphinx.ext.todo',
]
autosectionlabel_prefix_document = True
source_suffix = {'.rst': 'restructuredtext', '.md': 'markdown'}
myst_enable_extensions = ['colon_fence', 'deflist', 'tasklist']
myst_heading_anchors = 3
# The proposal is kept verbatim; its heading levels are not normalised.
suppress_warnings = ['myst.header']

language = 'zh_CN'
master_doc = 'index'
exclude_patterns = ['_build']
templates_path = []

html_theme = 'sphinx_rtd_theme'
html_title = 'CinemaOS 文档'
html_static_path = ['_static']
html_theme_options = {
    'navigation_depth': 3,
    'collapse_navigation': False,
    'style_external_links': True,
}
todo_include_todos = True

# The proposal uses ``plaintext`` fences; map them to the plain text lexer.
from pygments.lexers.special import TextLexer
from sphinx.highlighting import lexers as _lexers

_lexers['plaintext'] = TextLexer()
