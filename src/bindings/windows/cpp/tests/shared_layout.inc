// Included by the package test runner, using its checks and Windows bitmap helpers.
std::vector<std::string> split_fixture(std::string text, char separator) {
  std::vector<std::string> fields;
  std::stringstream stream(std::move(text));
  std::string field;
  while (std::getline(stream, field, separator)) fields.push_back(field);
  return fields;
}

TEST(shared_layout_geometry_and_rendering) {
  std::ifstream file(root + "/tests/fixtures/ExternalFixtures/layout/shared-layout.tsv", std::ios::binary);
  CHECK(static_cast<bool>(file));
  std::string line;
  std::size_t count = 0;
  while (std::getline(file, line)) {
    const auto fields = split_fixture(line, '\t');
    CHECK_EQ(fields.size(), 7u);
    if (fields.size() != 7u) continue;
    Style selected = style();
    selected.font_file = fonts_directory + fields[1];
    if (fields[2] != "-") selected.font_variations = {{0x77676874u, std::stof(fields[2])}};
    selected.image_provider = [](const std::string &source) -> std::optional<Image> {
      if (source != "shared-icon") return std::nullopt;
      auto pixels = std::make_shared<std::vector<std::uint8_t>>(8 * 4 * 4, std::uint8_t{0});
      for (std::size_t alpha = 3; alpha < pixels->size(); alpha += 4) (*pixels)[alpha] = 255;
      return Image(pixels, 8, 4, 32, false, 1.0f, ImageStretch::horizontal, 2.0f, 4.0f);
    };
    const float maximum = fields[3] == "-" ? std::numeric_limits<float>::infinity() : std::stof(fields[3]);
    const std::optional<float> first = fields[4] == "-" ? std::nullopt : std::optional<float>(std::stof(fields[4]));
    const Layout layout(math(fields[5]), selected, maximum, first);
    const auto expected = split_fixture(fields[6], ';');
    std::vector<std::array<float, 5>> actual = {{layout.width(), layout.ascent(), layout.descent(), layout.axis_height(), layout.widest_unbreakable_width()}};
    for (const auto &row : layout.rows()) actual.push_back({row.origin_x, row.origin_y, row.width, row.ascent, row.descent});
    CHECK_EQ(expected.size(), actual.size());
    for (std::size_t row = 0; row < std::min(expected.size(), actual.size()); row++) {
      const auto reference = split_fixture(expected[row], ',');
      CHECK_EQ(reference.size(), actual[row].size());
      for (std::size_t i = 0; i < std::min(reference.size(), actual[row].size()); i++) {
        check_near(__FILE__, __LINE__, actual[row][i], std::stof(reference[i]), 0.01, fields[0].c_str());
      }
    }
#if defined(_WIN32)
    const auto width = static_cast<std::uint32_t>(std::ceil(layout.width() + 32));
    const auto height = static_cast<std::uint32_t>(std::ceil(layout.ascent() + layout.descent() + 32));
    const float baseline = layout.ascent() + 16;
    const Picture bitmap = render(layout, 16, baseline, width, height);
    const auto ink = bitmap.ink(height);
    CHECK(ink[2] > ink[0] && ink[3] > ink[1]);
    CHECK(ink[0] >= 14 && static_cast<float>(ink[2]) <= 18 + layout.width());
    CHECK(ink[1] >= 14 && static_cast<float>(ink[3]) <= 18 + layout.ascent() + layout.descent());
    CHECK(bitmap.pixels == render(layout, 16, baseline, width, height).pixels);
#endif
    count++;
  }
  CHECK_EQ(count, 28u);
  std::cout << "Shared layout fixture: " << count << " geometry cases" << std::endl;
}

TEST(shared_external_corpus_is_bounded_and_repeatable) {
  std::size_t accepted = 0, rejected = 0;
  for (const std::string dataset : {"openstax-precalculus", "sre-mathspeak"}) {
    std::ifstream file(root + "/tests/fixtures/ExternalFixtures/Corpus/" + dataset + "/manifest.json", std::ios::binary);
    CHECK(static_cast<bool>(file));
    std::ostringstream buffer;
    buffer << file.rdbuf();
    const std::string text = buffer.str();
    const Json manifest = JsonReader(text).value();
    const Json *cases = manifest.member("cases");
    CHECK(cases != nullptr);
    if (!cases) continue;
    for (const Json &sample : cases->array) {
      const std::string id = sample.member("id")->string;
      const Json *expected = sample.member("expectedInvalidMarkup");
      try {
        const Node formula = math(sample.member("markup")->string);
        Style selected = style();
        selected.font_size = std::stof(sample.member("fontSize")->string);
        const Layout first(formula, selected), second(formula, selected);
        const std::array<float, 3> bounds = {first.width(), first.ascent(), first.descent()};
        CHECK((bounds == std::array<float, 3>{second.width(), second.ascent(), second.descent()}));
        for (float dimension : bounds) {
          if (!(std::isfinite(dimension) && dimension >= 0 && dimension <= 50000)) report(__FILE__, __LINE__, id + " is out of bounds");
        }
        CHECK(expected == nullptr);
        accepted++;
      } catch (const InvalidMarkup &failure) {
        if (!expected || failure.reason() != expected->string) report(__FILE__, __LINE__, id + ": " + failure.what());
        rejected++;
      } catch (const LayoutError &failure) {
        report(__FILE__, __LINE__, id + ": " + failure.what());
      }
    }
  }
  CHECK_EQ(accepted, 393u);
  CHECK_EQ(rejected, 3u);
  std::cout << "Shared external corpus: " << accepted << " layouts, " << rejected << " expected rejections" << std::endl;
}

TEST(shared_trees) {
  std::ifstream file(root + "/tests/fixtures/ExternalFixtures/layout/shared-trees.tsv", std::ios::binary);
  CHECK(static_cast<bool>(file));
  std::string line;
  std::size_t layouts = 0, refusals = 0;
  while (std::getline(file, line)) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    const auto fields = split_fixture(line, '\t');
    CHECK_EQ(fields.size(), 12u);
    if (fields.size() != 12u) continue;
    const auto repeated = [&fields](std::size_t text, std::size_t count) {
      std::string result;
      const std::size_t repeat = std::stoul(fields[count]);
      result.reserve(repeat * fields[text].size());
      for (std::size_t i = 0; i < repeat; i++) result += fields[text];
      return result;
    };
    Node leaf(fields[6]);
    leaf.text = repeated(7, 8);
    if (fields[9] != "-") leaf.attributes[fields[9]] = repeated(10, 11);
    // One leaf, as often as the case says.
    Node body(fields[4]);
    body.children.assign(std::stoul(fields[5]), leaf);
    for (std::size_t level = std::stoul(fields[3]); level > 0; level--) {
      Node parent("mrow");
      parent.children.push_back(std::move(body));
      body = std::move(parent);
    }
    Node tree("math");
    tree.children.push_back(std::move(body));
    std::string outcome;
    try {
      const Layout layout(tree, style());
      outcome = "layout";
      layouts++;
    } catch (const InvalidMarkup &) {
      outcome = "invalid";
      refusals++;
    } catch (const LimitExceeded &) {
      outcome = "limit";
      refusals++;
    } catch (const Unsupported &) {
      outcome = "unsupported";
      refusals++;
    }
    if (fields[1] != outcome) report(__FILE__, __LINE__, fields[0] + ": expected " + fields[1] + ", got " + outcome);
    if (fields[2] != "-") {
      const std::string reading = read(tree).text;
      if (fields[2] != reading) report(__FILE__, __LINE__, fields[0] + ": read as \"" + reading + "\", not \"" + fields[2] + "\"");
    }
  }
  CHECK_EQ(layouts, 7u);
  CHECK_EQ(refusals, 8u);
  std::cout << "Shared tree fixture: " << layouts << " layouts, " << refusals << " typed refusals" << std::endl;
}

TEST(shared_adversarial_markup) {
  std::ifstream file(root + "/tests/fixtures/ExternalFixtures/layout/shared-adversarial.tsv", std::ios::binary);
  CHECK(static_cast<bool>(file));
  std::string line;
  std::size_t layouts = 0, refusals = 0;
  while (std::getline(file, line)) {
    if (!line.empty() && line.back() == '\r') line.pop_back();
    auto fields = split_fixture(line, '\t');
    CHECK_EQ(fields.size(), 7u);
    if (fields.size() != 7u) continue;
    std::string markup = fields[3];
    const std::size_t repeat = std::stoul(fields[6]);
    markup.reserve(markup.size() + repeat * fields[4].size() + fields[5].size());
    for (std::size_t i = 0; i < repeat; i++) markup += fields[4];
    markup += fields[5];
    std::string outcome;
    try {
      const Node node = fields[1] == "xml" ? math(markup) : Node::parse_latex(markup);
      CHECK_EQ(read(node).text, read(node).text);
      const Layout layout(node, style());
      for (float value : {layout.width(), layout.ascent(), layout.descent()}) {
        CHECK(std::isfinite(value) && value >= 0 && value <= 50000);
      }
#if defined(_WIN32)
      render(layout, 8, 24, 64, 64);
#endif
      outcome = "layout";
      layouts++;
    } catch (const InvalidMarkup &) {
      outcome = "invalid";
      refusals++;
    } catch (const LimitExceeded &) {
      outcome = "limit";
      refusals++;
    } catch (const Unsupported &) {
      outcome = "unsupported";
      refusals++;
    }
    if (fields[2] != "bounded" && fields[2] != outcome) {
      report(__FILE__, __LINE__, fields[0] + ": expected " + fields[2] + ", got " + outcome);
    }
  }
  CHECK_EQ(layouts + refusals, 81u);
  CHECK(layouts >= 12);
  CHECK(refusals >= 12);
  std::cout << "Shared adversarial fixture: " << layouts << " layouts, " << refusals << " typed refusals" << std::endl;
}
