# Copyright 2026 devhusdk
"""Tests for the generated Python petstore client."""

import unittest

import httpx
from petstore_py.api.default import get_pet, list_pets
from petstore_py.client import Client

PET_ID = 7


def handler(request: httpx.Request) -> httpx.Response:
    """Serve the fixture petstore responses."""
    if request.method == "GET" and request.url.path == f"/pets/{PET_ID}":
        return httpx.Response(200, json={"id": PET_ID, "name": "Rex", "tag": "dog"})
    return httpx.Response(404)


class ClientPythonTest(unittest.TestCase):
    """Exercise the generated client against a mock transport."""

    def test_get_pet_decodes_fixture_response(self) -> None:
        """Decode the fixture pet response."""
        client = Client(base_url="http://petstore.test")
        client.set_httpx_client(
            httpx.Client(
                base_url="http://petstore.test", transport=httpx.MockTransport(handler)
            )
        )
        pet = get_pet.sync(pet_id=str(PET_ID), client=client)
        if pet is None:
            self.fail("get_pet returned no pet")
        assert pet.id == PET_ID
        assert pet.name == "Rex"
        assert pet.tag == "dog"

    def test_list_pets_operation_is_generated(self) -> None:
        """Generate the list_pets operation."""
        assert callable(list_pets.sync)


if __name__ == "__main__":
    unittest.main()
