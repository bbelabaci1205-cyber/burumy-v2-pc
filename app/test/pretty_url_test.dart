import 'package:flutter_test/flutter_test.dart';
import 'package:burumy/core/room_links.dart';

void main() {
  test('links show Korean and plain signs, keep link-shaping signs encoded', () {
    expect(prettyUrl('https://burumy.app/dm#u=%40sweetbake%3Atest&m=%EC%95%88%EB%85%95%20%ED%95%98%EC%84%B8%EC%9A%94'),
        'https://burumy.app/dm#u=@sweetbake:test&m=안녕 하세요');
    expect(prettyUrl('a.b/x?q=%26%3D%23%25%3F%2F'), 'a.b/x?q=%26%3D%23%25%3F%2F');
    expect(prettyUrl('a.b/%E2%80%AEevil%0A'), 'a.b/%E2%80%AEevil%0A');
    expect(prettyUrl('a.b/x%20%F0%9F%8E%82'), 'a.b/x 🎂');
  });
}
