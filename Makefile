# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later

# The manual. `make` builds the Info and HTML versions, `make pdf` needs TeX.
# The programs are built with cargo.

MAKEINFO = makeinfo
TEXI2PDF = texi2pdf
OUT = target/doc-manual
SOURCES = doc/copy.texi doc/requirements.texi

.PHONY: all info html pdf requirements clean

all: info html

info: $(OUT)/copy.info
html: $(OUT)/copy.html
pdf: $(OUT)/copy.pdf

$(OUT)/copy.info: $(SOURCES)
	mkdir -p $(OUT)
	$(MAKEINFO) --error-limit=1 --no-split -o $@ doc/copy.texi

$(OUT)/copy.html: $(SOURCES) doc/spacecraft.css
	mkdir -p $(OUT)
	$(MAKEINFO) --error-limit=1 --html --no-split --css-include=doc/spacecraft.css -o $@ doc/copy.texi

$(OUT)/copy.pdf: $(SOURCES)
	mkdir -p $(OUT)
	$(TEXI2PDF) --quiet --clean --texinfo=@afourpaper -I doc -o $@ doc/copy.texi

# doc/requirements.texi is made from doc/requirements.toml.
requirements:
	UPDATE_REQUIREMENTS=1 cargo test --test traceability the_manual

clean:
	rm -rf $(OUT)
