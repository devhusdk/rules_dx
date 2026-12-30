class BooksTest
  def test_books
    assert File.file?(File.expand_path("../lib/shelf/data/books.yml", __dir__))
    assert File.file?(File.expand_path("expected.txt", __dir__))
  end
end
