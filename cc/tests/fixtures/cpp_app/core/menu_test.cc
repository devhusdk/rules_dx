#include "cc/tests/fixtures/cpp_app/core/menu.h"

#include <sstream>
#include <vector>

#include "cc/tests/fixtures/cpp_app/core/group.h"
#include <gtest/gtest.h>

namespace pantry {
namespace {

constexpr long kCxx17 = 201703L;
constexpr double kWeight = 1.5;

static_assert(__cplusplus >= kCxx17, "cpp-app builds as C++17 or newer");

TEST(MenuTest, ParsesRows) {
  std::istringstream input("name,category,price_cents\nsoup,starter,650\n");
  const auto dishes = parse_menu(input);
  ASSERT_EQ(dishes.size(), 1U);
  EXPECT_EQ(dishes.at(0).name, "soup");
  EXPECT_EQ(dishes.at(0).price_cents, 650);
}

TEST(MenuTest, RejectsBadPrice) {
  std::istringstream input("name,category,price_cents\nsoup,starter,6x\n");
  EXPECT_THROW(parse_menu(input), ParseError);
}

TEST(MenuTest, RejectsMissingHeader) {
  std::istringstream input("soup,starter,650\n");
  EXPECT_THROW(parse_menu(input), ParseError);
}

TEST(MenuTest, RejectsWrongColumnCount) {
  std::istringstream input("name,category,price_cents\nsoup,starter\n");
  EXPECT_THROW(parse_menu(input), ParseError);
}

TEST(MenuTest, RejectsNonNumericPrice) {
  std::istringstream input("name,category,price_cents\nsoup,starter,abc\n");
  EXPECT_THROW(parse_menu(input), ParseError);
}

TEST(MenuTest, RejectsMissingFile) {
  EXPECT_THROW(load_menu("cc/tests/fixtures/cpp_app/core/absent.csv"),
               ParseError);
}

TEST(MenuTest, GeneratedHeaderCarriesVersion) { EXPECT_EQ(menu_version(), 3); }

TEST(MenuTest, LoadsPackagedResource) {
  const auto dishes = load_menu("cc/tests/fixtures/cpp_app/core/menu.csv");
  EXPECT_EQ(dishes.size(), 5U);
}

TEST(GroupTest, SumsByCategoryWithTemplates) {
  const auto dishes = load_menu("cc/tests/fixtures/cpp_app/core/menu.csv");
  const auto totals = group_sum(
      dishes, [](const Dish &dish) { return dish.category; },
      [](const Dish &dish) { return dish.price_cents; });
  ASSERT_EQ(totals.size(), 3U);
  EXPECT_EQ(totals.at("starter"), 1370);
  EXPECT_EQ(totals.at("main"), 3830);
  EXPECT_EQ(totals.at("dessert"), 790);
}

TEST(GroupTest, WorksForOtherRowTypes) {
  const std::vector<int> numbers = {1, 2, 3, 4, 5};
  const auto totals = group_sum(
      numbers, [](int n) { return n % 2 == 0; },
      [](int n) { return n * kWeight; });
  EXPECT_DOUBLE_EQ(totals.at(true), 9.0);
  EXPECT_DOUBLE_EQ(totals.at(false), 13.5);
}

} // namespace
} // namespace pantry
